use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

use crate::domain::job::Stage;
use crate::domain::naming::{
    latest_package_in_dir, latest_package_matching, package_file_name, song_label, unique_dir_name,
};
use crate::domain::project::Project;
use crate::domain::settings::Settings;
use crate::domain::timeline::Timeline;
use crate::error::{AppError, AppResult};
use crate::pipeline::decode::decode_to_wav;
use crate::pipeline::encode::encode_m4a_with;
use crate::pipeline::lyrics::tokens_to_timeline;
use crate::pipeline::package::{write_package, PackageInput};
use crate::pipeline::peaks::compute_peaks;
use crate::pipeline::reuse;
use crate::pipeline::split::{DemucsSplitter, SplitResultDto, Splitter};
use crate::pipeline::transcribe::{resolve_model, ModelConfig, Transcriber, WhisperTranscriber};
use crate::validation::validate;

pub struct AppState {
    pub projects: Mutex<HashMap<String, Project>>,
    pub base_dir: Mutex<PathBuf>,
    pub settings: Mutex<Settings>,
    pub settings_path: PathBuf,
    /// 正在执行解析（decode/split/transcribe）的任务 id，防止同一任务并行跑两套。
    pub running: Mutex<HashSet<String>>,
}

impl AppState {
    /// 测试用：直接指定工作目录，设置用默认值。
    pub fn new(base_dir: PathBuf) -> AppResult<Self> {
        let settings = Settings {
            workspace_dir: base_dir.clone(),
            ..Default::default()
        };
        let settings_path = base_dir.join("settings.json");
        let state = Self {
            projects: Mutex::new(HashMap::new()),
            base_dir: Mutex::new(base_dir),
            settings: Mutex::new(settings),
            settings_path,
            running: Mutex::new(HashSet::new()),
        };
        load_projects_in(&state)?;
        Ok(state)
    }

    /// 生产用：从配置目录加载 settings.json，工作目录取 settings.workspace_dir。
    pub fn from_config_dir(config_dir: PathBuf) -> AppResult<Self> {
        let settings_path = config_dir.join("settings.json");
        let settings = Settings::load(&settings_path)?;
        let state = Self {
            projects: Mutex::new(HashMap::new()),
            base_dir: Mutex::new(settings.workspace_dir.clone()),
            settings: Mutex::new(settings),
            settings_path,
            running: Mutex::new(HashSet::new()),
        };
        load_projects_in(&state)?;
        Ok(state)
    }

    /// 当前工作目录的快照（尽早释放锁）。
    pub fn workspace(&self) -> PathBuf {
        self.base_dir.lock().unwrap().clone()
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDto {
    pub id: String,
    pub stage: Stage,
    pub source: String,
    pub title: String,
    pub artist: String,
    pub model: String,
    pub created_at_ms: u128,
    pub duration_ms: Option<u64>,
    pub package_path: Option<String>,
    /// 分离后的人声/伴奏 WAV 路径（存在时返回），供审核页重启后恢复播放。
    pub vocal_path: Option<String>,
    pub instrumental_path: Option<String>,
    /// 原曲音轨：优先解码后的 work/input.wav，否则原始音频文件。
    pub original_path: Option<String>,
    /// 创建请求是否复用了已存在的同名同歌手任务（仅在 create 系列返回时可能为 true）。
    pub reused: bool,
}

/// 首页任务列表用的精简 DTO。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummaryDto {
    pub id: String,
    pub stage: Stage,
    pub source: String,
    pub title: String,
    pub artist: String,
    pub created_at_ms: u128,
}

fn to_dto(project: &Project) -> ProjectDto {
    ProjectDto {
        id: project.id.clone(),
        stage: project.stage,
        source: project.source.to_string_lossy().into_owned(),
        title: project.title.clone(),
        artist: project.artist.clone(),
        model: project.model.clone(),
        created_at_ms: project.created_at_ms,
        duration_ms: project.duration_ms,
        package_path: package_path_for(project),
        vocal_path: existing_stem(project, "vocals.wav"),
        instrumental_path: existing_stem(project, "instrumental.wav"),
        original_path: original_audio_path(project),
        reused: false,
    }
}

/// 审核页默认播放原曲：解码后的 PCM WAV 兼容性最好，未解码时回退原始音频。
fn original_audio_path(project: &Project) -> Option<String> {
    let wav = project.work_dir().join("input.wav");
    let path = if wav.exists() { wav } else { project.source.clone() };
    path.exists().then(|| path.to_string_lossy().into_owned())
}

/// 放行审核页播放所需的本地文件：原曲、分轨与解码 WAV。
fn allow_audio_assets(app: &tauri::AppHandle, project: &Project) {
    let scope = tauri::Manager::asset_protocol_scope(app);
    for dir in [project.stems_dir(), project.work_dir()] {
        if let Err(err) = scope.allow_directory(dir, true) {
            log::warn!("asset 协议放行目录失败: {err}");
        }
    }
    if let Err(err) = scope.allow_file(project.source.clone()) {
        log::warn!("asset 协议放行原始音频失败: {err}");
    }
}

/// 若 stem 文件存在则返回其路径。
fn existing_stem(project: &Project, file: &str) -> Option<String> {
    let path = project.stems_dir().join(file);
    if path.exists() {
        Some(path.to_string_lossy().into_owned())
    } else {
        None
    }
}

fn to_summary(meta: &crate::domain::project::ProjectMeta) -> ProjectSummaryDto {
    ProjectSummaryDto {
        id: meta.id.clone(),
        stage: meta.stage,
        source: meta.source.to_string_lossy().into_owned(),
        title: meta.title.clone(),
        artist: meta.artist.clone(),
        created_at_ms: meta.created_at_ms,
    }
}

/// 前端拉取的全局设置 DTO（camelCase）。
#[derive(Clone, Debug, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsDto {
    pub workspace_dir: String,
    pub default_model: String,
    pub export_dir: Option<String>,
    pub ffmpeg_path: Option<String>,
}

fn settings_to_dto(s: &Settings) -> SettingsDto {
    SettingsDto {
        workspace_dir: s.workspace_dir.to_string_lossy().into_owned(),
        default_model: s.default_model.clone(),
        export_dir: s.export_dir.as_ref().map(|p| p.to_string_lossy().into_owned()),
        ffmpeg_path: s.ffmpeg_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
    }
}

/// 更新设置的预览结果：工作目录变化时需前端确认迁移。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsChangeDto {
    pub needs_migration: bool,
    pub affected: usize,
}

/// 项目 work 目录下最近一次的 .kpkg 路径（若已打包；该目录仅属于当前项目）。
fn package_path_for(project: &Project) -> Option<String> {
    let name = latest_package_in_dir(&project.work_dir())?;
    Some(project.work_dir().join(name).to_string_lossy().into_owned())
}

/// 自定义导出目录下匹配当前「歌名 - 歌手 - 时间戳」或旧 `<id>.kpkg` 的最新包（若已打包）。
fn package_path_in_export_dir(project: &Project, export_dir: &Path) -> Option<String> {
    let name = latest_package_matching(export_dir, &project.id, &project.title, &project.artist)?;
    Some(export_dir.join(name).to_string_lossy().into_owned())
}

/// 核心逻辑（可单测）：创建项目并登记到状态表（默认配置）。
pub fn create_project_in(state: &AppState, source: &Path) -> AppResult<ProjectDto> {
    create_project_with_config_in(state, source, "", "", "medium")
}

/// 核心逻辑（可单测）：带配置创建项目并登记到状态表。
///
/// 若已存在「同名同歌手 + 同一音源」的任务，不新建目录，直接复用该任务
/// （`reused = true`），已完成的 decode / 分离 / 转录 / 审核 / 打包产物原样保留。
pub fn create_project_with_config_in(
    state: &AppState,
    source: &Path,
    title: &str,
    artist: &str,
    model: &str,
) -> AppResult<ProjectDto> {
    let label = song_label(title, artist);
    let existing = {
        let projects = state.projects.lock().unwrap();
        projects
            .values()
            .find(|p| {
                song_label(&p.title, &p.artist) == label && reuse::same_source(&p.source, source)
            })
            .cloned()
    };
    if let Some(project) = existing {
        let mut dto = to_dto(&project);
        dto.reused = true;
        return Ok(dto);
    }
    let project = Project::create_with_config(&state.workspace(), source, title, artist, model)?;
    let dto = to_dto(&project);
    state.projects.lock().unwrap().insert(project.id.clone(), project);
    Ok(dto)
}

/// 核心逻辑（可单测）：启动时从磁盘扫描落盘项目，重建内存状态表。
pub fn load_projects_in(state: &AppState) -> AppResult<usize> {
    let workspace = state.workspace();
    let loaded = Project::list(&workspace)?;
    let mut projects = state.projects.lock().unwrap();
    projects.clear();
    let count = loaded.len();
    for project in loaded {
        projects.insert(project.id.clone(), project);
    }
    Ok(count)
}

/// 核心逻辑（可单测）：预览设置变更。工作目录未变则直接写盘；变化则只返回受影响任务数，
/// 不落盘、不改状态，待前端确认后调 `confirm_migration_in`。
pub fn update_settings_in(state: &AppState, new: Settings) -> AppResult<SettingsChangeDto> {
    let old_workspace = state.workspace();
    if new.workspace_dir == old_workspace {
        new.save(&state.settings_path)?;
        *state.settings.lock().unwrap() = new;
        return Ok(SettingsChangeDto {
            needs_migration: false,
            affected: 0,
        });
    }
    let affected = Project::list(&old_workspace)?.len();
    Ok(SettingsChangeDto {
        needs_migration: true,
        affected,
    })
}

/// 跨卷搬移目录：同卷优先 rename（原子、快），EXDEV（os error 18）时回退为
/// 「递归复制 → 校验字节数 → 删除源目录」。失败时清理半拷贝目标，源目录保持完整。
fn move_dir_tree(from: &Path, to: &Path) -> AppResult<()> {
    move_dir_tree_with(from, to, |a, b| std::fs::rename(a, b))
}

fn move_dir_tree_with<F>(from: &Path, to: &Path, rename: F) -> AppResult<()>
where
    F: Fn(&Path, &Path) -> std::io::Result<()>,
{
    match rename(from, to) {
        Ok(()) => return Ok(()),
        Err(e) if e.raw_os_error() == Some(18) => {}
        Err(e) => return Err(e.into()),
    }
    let result = (|| -> AppResult<()> {
        copy_dir_tree(from, to)?;
        std::fs::remove_dir_all(from)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(to);
    }
    result
}

fn copy_dir_tree(from: &Path, to: &Path) -> AppResult<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        let meta = std::fs::symlink_metadata(&src)?;
        if meta.file_type().is_symlink() {
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(std::fs::read_link(&src)?, &dst)?;
            }
            #[cfg(not(unix))]
            {
                std::fs::copy(&src, &dst)?;
            }
        } else if meta.is_dir() {
            copy_dir_tree(&src, &dst)?;
        } else {
            let copied = std::fs::copy(&src, &dst)?;
            if copied != meta.len() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("copy size mismatch: {}", src.display()),
                )
                .into());
            }
        }
    }
    Ok(())
}

/// 核心逻辑（可单测）：确认工作目录迁移——搬项目目录、更新 base_dir 与内存表、写盘。
/// 任一步失败则把已搬目录搬回旧路径，状态保持旧值（整体回滚）。
pub fn confirm_migration_in(state: &AppState, new: Settings) -> AppResult<()> {
    let old_workspace = state.workspace();
    let old_settings = state.settings.lock().unwrap().clone();
    let new_workspace = new.workspace_dir.clone();
    let old_projects = old_workspace.join("projects");
    let new_projects = new_workspace.join("projects");

    // 目标 projects 必须可建：若已被文件占据，rename 会失败——提前失败以触发回滚路径。
    std::fs::create_dir_all(&new_workspace)?;
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let result = (|| -> AppResult<()> {
        std::fs::create_dir_all(&new_projects)?;
        let entries = match std::fs::read_dir(&old_projects) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        for entry in entries {
            let entry = entry?;
            if !entry.path().is_dir() {
                continue;
            }
            let from = entry.path();
            let to = new_projects.join(entry.file_name());
            move_dir_tree(&from, &to)?;
            moved.push((from, to));
        }
        Ok(())
    })();

    if let Err(err) = result {
        for (from, to) in moved {
            let _ = move_dir_tree(&to, &from);
        }
        return Err(err);
    }

    // 迁移成功：交换状态并写盘；写盘失败也回滚目录与状态。
    *state.settings.lock().unwrap() = new.clone();
    if let Err(err) = new.save(&state.settings_path) {
        for (from, to) in &moved {
            let _ = move_dir_tree(to, from);
        }
        *state.settings.lock().unwrap() = old_settings;
        return Err(err);
    }
    *state.base_dir.lock().unwrap() = new_workspace.clone();
    // 以磁盘真实目录重建内存表（目录名不再等于 id，迁移保持原目录名）。
    load_projects_in(state)?;
    Ok(())
}

/// 核心逻辑（可单测）：列出全部项目（按创建时间倒序）。
pub fn list_projects_in(state: &AppState) -> AppResult<Vec<ProjectSummaryDto>> {
    Ok(Project::list(&state.workspace())?
        .iter()
        .map(|project| to_summary(&project.meta()))
        .collect())
}

/// 核心逻辑（可单测）：更新项目配置（标题/歌手/模型）并写盘；
/// 歌名或歌手变化时同步把任务目录重命名为新的「歌名 - 歌手」（冲突追加序号）。
pub fn update_project_config_in(
    state: &AppState,
    project_id: &str,
    title: &str,
    artist: &str,
    model: &str,
) -> AppResult<ProjectDto> {
    let mut project = lookup_project(state, project_id)?;
    let old_root = project.root.clone();
    let projects_root = state.workspace().join("projects");
    let old_dir_name = old_root.file_name().and_then(|s| s.to_str());
    let new_root = projects_root.join(unique_dir_name(
        &projects_root,
        title,
        artist,
        old_dir_name,
    ));
    let renamed = new_root != old_root;
    if renamed {
        std::fs::rename(&old_root, &new_root)?;
    }
    project.root = new_root;
    project.title = title.to_string();
    project.artist = artist.to_string();
    project.model = model.to_string();
    if let Err(err) = project.write_meta() {
        if renamed {
            let _ = std::fs::rename(&project.root, &old_root);
        }
        return Err(err);
    }
    if let Some(stored) = state.projects.lock().unwrap().get_mut(project_id) {
        stored.root = project.root.clone();
        stored.title = title.to_string();
        stored.artist = artist.to_string();
        stored.model = model.to_string();
    }
    Ok(to_dto(&project))
}

/// 核心逻辑（可单测）：读取项目审核后的时间轴（支持重启后继续审核）。
pub fn get_timeline_in(state: &AppState, project_id: &str) -> AppResult<Timeline> {
    let project = lookup_project(state, project_id)?;
    let path = project.work_dir().join("timeline.json");
    let json = std::fs::read_to_string(&path)
        .map_err(|e| AppError::InvalidProject(format!("读取时间轴失败 {}: {e}", path.display())))?;
    serde_json::from_str(&json)
        .map_err(|e| AppError::InvalidProject(format!("解析时间轴失败: {e}")))
}

/// 核心逻辑（可单测）：删除项目（目录 + 内存表）。
pub fn delete_project_in(state: &AppState, project_id: &str) -> AppResult<()> {
    let project = lookup_project(state, project_id)?;
    std::fs::remove_dir_all(&project.root)?;
    state.projects.lock().unwrap().remove(project_id);
    Ok(())
}

/// 核心逻辑（可单测）：从状态表取出项目克隆，避免在持锁期间跑长任务。
pub fn lookup_project(state: &AppState, project_id: &str) -> AppResult<Project> {
    let projects = state.projects.lock().unwrap();
    projects
        .get(project_id)
        .cloned()
        .ok_or_else(|| AppError::InvalidProject(format!("未知项目: {project_id}")))
}

/// 正在解析任务的占位标记；Drop 时自动释放，防止同一任务并行跑两套。
struct RunningGuard<'a> {
    state: &'a AppState,
    project_id: String,
}

impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        self.state.running.lock().unwrap().remove(&self.project_id);
    }
}

fn begin_running<'a>(state: &'a AppState, project_id: &str) -> AppResult<RunningGuard<'a>> {
    let mut running = state.running.lock().unwrap();
    if !running.insert(project_id.to_string()) {
        return Err(AppError::Validation(format!(
            "任务正在解析中，请稍候: {project_id}"
        )));
    }
    Ok(RunningGuard {
        state,
        project_id: project_id.to_string(),
    })
}

fn set_stage(state: &AppState, project_id: &str, stage: Stage) {
    if let Some(project) = state.projects.lock().unwrap().get_mut(project_id) {
        project.stage = stage;
        if let Err(err) = project.write_meta() {
            log::warn!("项目阶段写盘失败 {project_id}: {err}");
        }
    }
}

/// 长任务核心：解码 → 分离 → 写回 stems。运行于 spawn_blocking。
///
/// 断点续跑：`input.wav` 指纹与源文件一致则跳过解码；两条 stem 指纹与
/// `input.wav` 一致则跳过 Demucs 分离（最耗时的一步）。
fn decode_split_blocking(
    source: PathBuf,
    work_dir: PathBuf,
    stems_dir: PathBuf,
) -> AppResult<SplitResultDto> {
    let input_wav = work_dir.join("input.wav");
    if !reuse::input_ready(&source, &work_dir) {
        decode_to_wav(&source, &input_wav, 44100, 2)?;
        reuse::mark_input_ready(&source, &work_dir)?;
    }
    if reuse::stems_ready(&work_dir, &stems_dir) {
        let duration_ms = wav_duration_ms(&input_wav)?;
        return Ok(SplitResultDto {
            vocals_path: stems_dir.join("vocals.wav").to_string_lossy().into_owned(),
            instrumental_path: stems_dir
                .join("instrumental.wav")
                .to_string_lossy()
                .into_owned(),
            duration_ms,
        });
    }
    let splitter = DemucsSplitter::with_default_model();
    let result = splitter.split(&input_wav, &stems_dir)?;
    reuse::mark_stems_ready(&work_dir, &stems_dir)?;
    Ok(result)
}

/// 转写输入 WAV：使用原始混音 `work/input.wav`（与 karaoke-gen 一致）。
///
/// Whisper 训练于带伴奏的真实混音；demucs 分离后的 `stems/vocals.wav` 带有
/// 谐波/瞬态伪影，实测同模型字错误率从 ~13% 升至 ~60%。分离产物仅用于
/// 伴奏播放、波形与能量谷重分配。
fn transcribe_wav_path(project: &Project) -> PathBuf {
    project.work_dir().join("input.wav")
}

/// 从标准化 WAV 读取时长（毫秒），用于时间轴初稿的 durationMs。
fn wav_duration_ms(path: &Path) -> AppResult<u64> {
    let reader = hound::WavReader::open(path)
        .map_err(|e| AppError::Transcribe(format!("读取 WAV 时长失败: {e}")))?;
    let spec = reader.spec();
    let frames = reader.duration() as u64;
    Ok(((frames * 1000) + (spec.sample_rate as u64 / 2)) / spec.sample_rate as u64)
}

/// 写回 work/timeline.json。
fn write_timeline(timeline: &Timeline, work_dir: &Path) -> AppResult<()> {
    let json = serde_json::to_string_pretty(timeline)
        .map_err(|e| AppError::Transcribe(format!("序列化时间轴失败: {e}")))?;
    std::fs::write(work_dir.join("timeline.json"), json)?;
    Ok(())
}

/// 长任务核心：解析模型 → 转写 → 归一化 → 写 timeline.json。运行于 spawn_blocking。
///
/// 断点续跑：已有时间轴与当前模型、`input.wav` 匹配时跳过 Whisper；
/// 仅参考歌词有更新时，在既有时间轴上重跑对齐而不重跑转写。
fn transcribe_blocking(
    wav: PathBuf,
    work_dir: PathBuf,
    cache_dir: PathBuf,
    model: String,
) -> AppResult<Timeline> {
    if let Some(existing) = reuse::reusable_timeline(&wav, &work_dir, &model) {
        if !reuse::reference_changed(&work_dir) {
            return Ok(existing);
        }
        let aligned = crate::pipeline::lyrics_reference::apply_reference_if_present(existing, &work_dir)?;
        write_timeline(&aligned, &work_dir)?;
        reuse::mark_transcribed(&wav, &work_dir, &model)?;
        return Ok(aligned);
    }
    let duration_ms = wav_duration_ms(&wav)?;
    let config = ModelConfig::new(model.as_str());
    let model_path = resolve_model(&config, &cache_dir)?;
    let tokens = WhisperTranscriber.transcribe(&wav, &model_path)?;
    let timeline = tokens_to_timeline(tokens, duration_ms);
    let timeline = crate::pipeline::lyrics_reference::apply_reference_if_present(timeline, &work_dir)?;
    write_timeline(&timeline, &work_dir)?;
    reuse::mark_transcribed(&wav, &work_dir, &model)?;
    Ok(timeline)
}

/// 核心逻辑（可单测）：把审核后的时间轴写回项目的 work/timeline.json。
pub fn save_timeline_in(state: &AppState, project_id: &str, timeline: &Timeline) -> AppResult<()> {
    let project = lookup_project(state, project_id)?;
    let json = serde_json::to_string_pretty(timeline)
        .map_err(|e| AppError::Validation(format!("序列化时间轴失败: {e}")))?;
    std::fs::write(project.work_dir().join("timeline.json"), json)?;
    Ok(())
}

/// 核心逻辑（可单测）：校验 → 保存时间轴 → 可选转导唱轨 → 打包 → 更新阶段。
/// 校验失败时不写任何文件；m4a 编码失败只记警告，包中省略该可选条目。
pub fn package_project_in(
    state: &AppState,
    project_id: &str,
    timeline: &Timeline,
    title: &str,
    artist: &str,
) -> AppResult<String> {
    let report = validate(timeline, timeline.duration_ms);
    if !report.errors.is_empty() {
        return Err(AppError::Validation(report.errors.join("; ")));
    }
    save_timeline_in(state, project_id, timeline)?;

    let project = lookup_project(state, project_id)?;
    let work_dir = project.work_dir();
    let stems_dir = project.stems_dir();
    let settings = state.settings.lock().unwrap().clone();

    let vocal_m4a = {
        let vocals_wav = stems_dir.join("vocals.wav");
        if vocals_wav.exists() {
            let out = work_dir.join("vocal.m4a");
            if reuse::vocal_m4a_fresh(&out, &vocals_wav) {
                Some(out)
            } else {
                match encode_m4a_with(
                    &vocals_wav,
                    &out,
                    settings.ffmpeg_path.as_deref(),
                ) {
                    Ok(()) => Some(out),
                    Err(err) => {
                        log::warn!("导唱轨编码失败，包中省略 vocal.m4a: {err}");
                        None
                    }
                }
            }
        } else {
            log::warn!("未找到 vocals.wav，包中省略 vocal.m4a");
            None
        }
    };

    let mut input = PackageInput::new(
        timeline.clone(),
        stems_dir.join("instrumental.wav"),
        title.to_string(),
        artist.to_string(),
        timeline.duration_ms,
    );
    input.vocal_m4a = vocal_m4a;
    let now = chrono::Local::now();
    let out = match &settings.export_dir {
        Some(dir) => {
            std::fs::create_dir_all(dir)?;
            dir.join(package_file_name(title, artist, dir, now))
        }
        None => work_dir.join(package_file_name(title, artist, &work_dir, now)),
    };
    write_package(&input, &out)?;
    set_stage(state, project_id, Stage::Packaged);
    Ok(out.to_string_lossy().into_owned())
}

/// 校验 stem 白名单并解析到 stems_dir 下对应的 WAV。
fn stem_wav_path(state: &AppState, project_id: &str, stem: &str) -> AppResult<PathBuf> {
    let project = lookup_project(state, project_id)?;
    let file = match stem {
        "instrumental" => "instrumental.wav",
        "vocals" => "vocals.wav",
        other => return Err(AppError::Validation(format!("未知 stem: {other}"))),
    };
    Ok(project.stems_dir().join(file))
}

/// 核心逻辑（可单测）：读取 stem WAV 的稀疏峰值（100 点/秒）。
#[cfg(test)]
fn get_peaks_in(state: &AppState, project_id: &str, stem: &str) -> AppResult<Vec<f32>> {
    compute_peaks(&stem_wav_path(state, project_id, stem)?, 100)
}

#[tauri::command]
pub fn create_project(source: String, state: tauri::State<'_, AppState>) -> Result<ProjectDto, String> {
    create_project_in(&state, Path::new(&source)).map_err(|e| e.to_string())
}

/// 带配置创建项目（首页「新增解析任务」）。
#[tauri::command]
pub fn create_project_configured(
    source: String,
    title: String,
    artist: String,
    model: String,
    state: tauri::State<'_, AppState>,
) -> Result<ProjectDto, String> {
    create_project_with_config_in(&state, Path::new(&source), &title, &artist, &model)
        .map_err(|e| e.to_string())
}

/// 启动/首页拉取任务列表。
#[tauri::command]
pub fn list_projects(state: tauri::State<'_, AppState>) -> Result<Vec<ProjectSummaryDto>, String> {
    list_projects_in(&state).map_err(|e| e.to_string())
}

/// 详情页加载单个项目配置与阶段。
#[tauri::command]
pub fn get_project(
    project_id: String,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<ProjectDto, String> {
    let project = lookup_project(&state, &project_id).map_err(|e| e.to_string())?;
    // 重启后继续审核：重新放行原曲与分轨，否则 <audio> 无法播放。
    allow_audio_assets(&app, &project);
    let mut dto = to_dto(&project);
    // 自定义导出目录时 work/ 下没有包，补查 exportDir。
    if dto.package_path.is_none() {
        if let Some(dir) = state.settings.lock().unwrap().export_dir.clone() {
            dto.package_path = package_path_in_export_dir(&project, &dir);
        }
    }
    Ok(dto)
}

/// 详情页更新项目配置（仅 draft 阶段由前端约束）。
#[tauri::command]
pub fn update_project_config(
    project_id: String,
    title: String,
    artist: String,
    model: String,
    state: tauri::State<'_, AppState>,
) -> Result<ProjectDto, String> {
    update_project_config_in(&state, &project_id, &title, &artist, &model)
        .map_err(|e| e.to_string())
}

/// 前端拉取全局设置。
#[tauri::command]
pub fn get_settings(state: tauri::State<'_, AppState>) -> Result<SettingsDto, String> {
    Ok(settings_to_dto(&state.settings.lock().unwrap()))
}

/// 更新全局设置：工作目录未变直接落盘；变化返回迁移预览，待前端确认。
#[tauri::command]
pub fn update_settings(
    settings: SettingsDto,
    state: tauri::State<'_, AppState>,
) -> Result<SettingsChangeDto, String> {
    let new = settings_from_dto(&settings)?;
    update_settings_in(&state, new).map_err(|e| e.to_string())
}

/// 确认工作目录迁移（前端预览确认后调用）。
#[tauri::command]
pub fn confirm_migration(
    settings: SettingsDto,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let new = settings_from_dto(&settings)?;
    confirm_migration_in(&state, new).map_err(|e| e.to_string())
}

fn settings_from_dto(dto: &SettingsDto) -> AppResult<Settings> {
    let parse_path = |s: &String| -> PathBuf { PathBuf::from(s) };
    Ok(Settings {
        workspace_dir: parse_path(&dto.workspace_dir),
        default_model: dto.default_model.clone(),
        export_dir: dto.export_dir.as_ref().map(parse_path),
        ffmpeg_path: dto.ffmpeg_path.as_ref().map(parse_path),
    })
}

/// 进入审核时读取 work/timeline.json。
#[tauri::command]
pub fn get_timeline(project_id: String, state: tauri::State<'_, AppState>) -> Result<Timeline, String> {
    get_timeline_in(&state, &project_id).map_err(|e| e.to_string())
}

/// 删除任务（目录 + 内存表）。
#[tauri::command]
pub fn delete_project(project_id: String, state: tauri::State<'_, AppState>) -> Result<(), String> {
    delete_project_in(&state, &project_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn decode_and_split(
    project_id: String,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<SplitResultDto, String> {
    let _guard = begin_running(&state, &project_id).map_err(|e| e.to_string())?;
    // 持锁期间仅克隆路径，随后立刻释放，长任务在 blocking 线程执行。
    let project = lookup_project(&state, &project_id).map_err(|e| e.to_string())?;
    // 审核页通过 asset 协议播放原曲与分轨：运行时放行对应文件/目录。
    allow_audio_assets(&app, &project);
    set_stage(&state, &project_id, Stage::Separating);
    let source = project.source.clone();
    let work_dir = project.work_dir();
    let stems_dir = project.stems_dir();
    let result = tokio::task::spawn_blocking(move || {
        decode_split_blocking(source, work_dir, stems_dir)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    Ok(result)
}

/// 对已分离项目做 Whisper 转录，产出时间轴初稿并写入 work/timeline.json。
#[tauri::command]
pub async fn transcribe_project(
    project_id: String,
    model: String,
    state: tauri::State<'_, AppState>,
) -> Result<Timeline, String> {
    let _guard = begin_running(&state, &project_id).map_err(|e| e.to_string())?;
    let project = lookup_project(&state, &project_id).map_err(|e| e.to_string())?;
    set_stage(&state, &project_id, Stage::Transcribing);
    let work_dir = project.work_dir();
    let wav = transcribe_wav_path(&project);
    let cache_dir = state.workspace().join("models");
    let timeline = tokio::task::spawn_blocking(move || transcribe_blocking(wav, work_dir, cache_dir, model))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    set_stage(&state, &project_id, Stage::Reviewing);
    Ok(timeline)
}

/// 导入/更新参考歌词，并立即对已有时间轴重跑对齐；返回是否成功应用对齐。
#[tauri::command]
pub fn import_reference_lyrics(
    project_id: String,
    text: String,
    state: tauri::State<'_, AppState>,
) -> Result<bool, String> {
    use crate::pipeline::lyrics_reference::align_to_reference;

    let project = lookup_project(&state, &project_id).map_err(|e| e.to_string())?;
    let work_dir = project.work_dir();
    std::fs::write(work_dir.join("reference-lyrics.txt"), text.as_bytes())
        .map_err(|e| e.to_string())?;
    let timeline_path = work_dir.join("timeline.json");
    if !timeline_path.is_file() {
        return Ok(false);
    }
    let raw = std::fs::read_to_string(&timeline_path).map_err(|e| e.to_string())?;
    let timeline: Timeline = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    match align_to_reference(&timeline, &text) {
        Some(aligned) => {
            let json = serde_json::to_string_pretty(&aligned).map_err(|e| e.to_string())?;
            std::fs::write(&timeline_path, json).map_err(|e| e.to_string())?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// 审核完成后保存时间轴，覆盖 work/timeline.json。
#[tauri::command]
pub fn save_timeline(
    project_id: String,
    timeline: Timeline,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    save_timeline_in(&state, &project_id, &timeline).map_err(|e| e.to_string())
}

/// 打包当前项目：校验通过后产出 `<歌名> - <歌手> - <时间戳>.kpkg` 并返回路径。
#[tauri::command]
pub fn package_project(
    project_id: String,
    timeline: Timeline,
    title: String,
    artist: String,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    package_project_in(&state, &project_id, &timeline, &title, &artist).map_err(|e| e.to_string())
}

/// 前端波形图用：后端预计算 100 点/秒的稀疏峰值，避免前端解码大 WAV。
#[tauri::command]
pub async fn get_peaks(
    project_id: String,
    stem: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<f32>, String> {
    let wav = stem_wav_path(&state, &project_id, &stem).map_err(|e| e.to_string())?;
    tokio::task::spawn_blocking(move || compute_peaks(&wav, 100))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::job::Stage;
    use std::path::PathBuf;

    fn test_state() -> (AppState, tempfile::TempDir) {
        let tmp = tempfile::tempdir().unwrap();
        let state = AppState::new(tmp.path().to_path_buf()).unwrap();
        (state, tmp)
    }

    #[test]
    fn from_config_dir_uses_settings_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("config");
        let workspace = tmp.path().join("workspace");
        std::fs::create_dir_all(&config).unwrap();
        let settings = crate::domain::settings::Settings {
            workspace_dir: workspace.clone(),
            ..Default::default()
        };
        settings.save(&config.join("settings.json")).unwrap();

        let state = AppState::from_config_dir(config.clone()).unwrap();
        assert_eq!(state.workspace(), workspace, "工作目录应取 settings");
        assert_eq!(state.settings_path, config.join("settings.json"));
        assert_eq!(state.settings.lock().unwrap().default_model, "medium");
    }

    #[test]
    fn saving_settings_keeps_settings_json_a_regular_file() {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("config");
        std::fs::create_dir_all(&config).unwrap();
        let state = AppState::from_config_dir(config.clone()).unwrap();

        let mut updated = state.settings.lock().unwrap().clone();
        updated.default_model = "small".into();
        update_settings_in(&state, updated).unwrap();

        let settings_file = config.join("settings.json");
        assert!(settings_file.is_file(), "settings.json 必须是文件而非目录");
        let restored = AppState::from_config_dir(config.clone()).unwrap();
        assert_eq!(restored.settings.lock().unwrap().default_model, "small");
    }

    #[test]
    fn create_project_in_stores_and_returns_dto() {
        let (state, _tmp) = test_state();
        let source = PathBuf::from("/songs/demo.mp3");

        let dto = create_project_in(&state, &source).unwrap();

        assert!(!dto.id.is_empty());
        assert_eq!(dto.source, source.to_string_lossy());
        assert_eq!(dto.stage, Stage::Draft);
        let projects = state.projects.lock().unwrap();
        assert_eq!(projects.len(), 1);
        assert!(projects.contains_key(&dto.id));
        let p = projects.get(&dto.id).unwrap();
        assert!(p.root.join("stems").is_dir());
        assert!(p.root.join("work").is_dir());
    }

    #[test]
    fn reference_lyrics_file_corrects_timeline_when_present() {
        use crate::domain::timeline::{LyricLine, LyricWord};
        use crate::pipeline::lyrics_reference::apply_reference_if_present;

        let (state, _tmp) = test_state();
        let project = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();
        let work_dir = lookup_project(&state, &project.id).unwrap().work_dir();
        std::fs::write(
            work_dir.join("reference-lyrics.txt"),
            "从靠近走到结局告别的话不想听\n",
        )
        .unwrap();

        let tl = Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 10_000,
            offset_ms: 0,
            lines: vec![LyricLine {
                id: "l1".into(),
                start_ms: 1_000,
                end_ms: 3_000,
                text: "從靠近走到結局告別的話不消停".into(),
                words: "從靠近走到結局告別的話不消停"
                    .chars()
                    .enumerate()
                    .map(|(i, c)| LyricWord {
                        text: c.to_string(),
                        start_ms: 1_000 + i as u64 * 100,
                        end_ms: 1_000 + (i as u64 + 1) * 100,
                        reviewed: false,
                    })
                    .collect(),
            }],
        };

        let aligned = apply_reference_if_present(tl, &work_dir).unwrap();
        assert_eq!(aligned.lines[0].text, "从靠近走到结局告别的话不想听");
    }

    #[test]
    fn transcribe_reads_original_mix_not_vocals_stem() {
        let (state, _tmp) = test_state();
        let project = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();
        let stored = lookup_project(&state, &project.id).unwrap();

        let path = transcribe_wav_path(&stored);

        // Whisper 训练分布为带伴奏原曲；分离人声会把同模型字错误率从 ~13% 拉高到 ~60%。
        // 与 karaoke-gen 一致：分离只用于伴奏/波形，转写走原始混音。
        assert_eq!(path, stored.work_dir().join("input.wav"));
        assert_ne!(path, stored.stems_dir().join("vocals.wav"));
    }

    #[test]
    fn lookup_unknown_project_is_rejected() {
        let (state, _tmp) = test_state();
        let result = lookup_project(&state, "does-not-exist");
        assert!(result.is_err(), "未知 project_id 应返回 Err");
    }

    #[test]
    fn get_peaks_reads_stem_wav() {
        use hound::{SampleFormat, WavSpec, WavWriter};

        let (state, _tmp) = test_state();
        let project = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();
        let wav = state
            .projects
            .lock()
            .unwrap()
            .get(&project.id)
            .unwrap()
            .stems_dir()
            .join("vocals.wav");
        let spec = WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        };
        let mut writer = WavWriter::create(wav, spec).unwrap();
        for _ in 0..44_100 {
            writer.write_sample(0.5f32).unwrap();
        }
        writer.finalize().unwrap();

        let peaks = get_peaks_in(&state, &project.id, "vocals").unwrap();

        assert_eq!(peaks.len(), 100);
        assert!(peaks.iter().all(|p| (p - 0.5).abs() < 1e-6));
    }

    #[test]
    fn get_peaks_rejects_unknown_stem() {
        let (state, _tmp) = test_state();
        let project = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();

        let result = get_peaks_in(&state, &project.id, "drums");

        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("drums"));
    }

    #[test]
    fn save_timeline_writes_json() {
        use crate::domain::timeline::{LyricLine, LyricWord};

        let (state, _tmp) = test_state();
        let project = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();
        let timeline = Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 10_000,
            offset_ms: -120,
            lines: vec![LyricLine {
                id: "l1".into(),
                start_ms: 1_000,
                end_ms: 3_000,
                text: "你好世界".into(),
                words: vec![LyricWord {
                    text: "你好".into(),
                    start_ms: 1_000,
                    end_ms: 2_000,
                    reviewed: true,
                }],
            }],
        };

        save_timeline_in(&state, &project.id, &timeline).unwrap();

        let path = state
            .projects
            .lock()
            .unwrap()
            .get(&project.id)
            .unwrap()
            .work_dir()
            .join("timeline.json");
        let written = std::fs::read_to_string(&path).expect("timeline.json 应存在");
        let restored: Timeline = serde_json::from_str(&written).expect("应可反序列化回 Timeline");
        assert_eq!(restored, timeline);
    }

    #[test]
    fn package_project_validates_before_write() {
        use crate::domain::timeline::{LyricLine, LyricWord};

        let (state, _tmp) = test_state();
        let project = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();
        let timeline = Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 10_000,
            offset_ms: 0,
            lines: vec![
                LyricLine {
                    id: "l1".into(),
                    start_ms: 1_000,
                    end_ms: 3_000,
                    text: "甲".into(),
                    words: vec![LyricWord {
                        text: "甲".into(),
                        start_ms: 1_000,
                        end_ms: 3_000,
                        reviewed: false,
                    }],
                },
                LyricLine {
                    id: "l2".into(),
                    start_ms: 2_500,
                    end_ms: 9_500,
                    text: "乙".into(),
                    words: vec![LyricWord {
                        text: "乙".into(),
                        start_ms: 2_500,
                        end_ms: 9_500,
                        reviewed: false,
                    }],
                },
            ],
        };

        let result = package_project_in(&state, &project.id, &timeline, "标题", "歌手");

        assert!(result.is_err(), "重叠时间轴应被拒绝");
        assert!(result.unwrap_err().to_string().contains("overlap"));
        let work_dir = state
            .projects
            .lock()
            .unwrap()
            .get(&project.id)
            .unwrap()
            .work_dir();
        let has_package = std::fs::read_dir(&work_dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().ends_with(".kpkg"));
        assert!(!has_package, "不应产生包");
        assert!(!work_dir.join("timeline.json").exists(), "校验失败不应写文件");
    }

    #[test]
    fn package_project_writes_package_and_marks_packaged() {
        use hound::{SampleFormat, WavSpec, WavWriter};
        use zip::ZipArchive;

        let (state, _tmp) = test_state();
        let project = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();
        let stems = state
            .projects
            .lock()
            .unwrap()
            .get(&project.id)
            .unwrap()
            .stems_dir();
        std::fs::write(stems.join("instrumental.wav"), b"RIFF-fake").unwrap();
        let spec = WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        };
        let mut writer = WavWriter::create(stems.join("vocals.wav"), spec).unwrap();
        for _ in 0..4_410 {
            writer.write_sample(0.0f32).unwrap();
            writer.write_sample(0.0f32).unwrap();
        }
        writer.finalize().unwrap();

        let timeline = Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 10_000,
            offset_ms: 0,
            lines: vec![crate::domain::timeline::LyricLine {
                id: "l1".into(),
                start_ms: 1_000,
                end_ms: 9_500,
                text: "歌".into(),
                words: vec![crate::domain::timeline::LyricWord {
                    text: "歌".into(),
                    start_ms: 1_000,
                    end_ms: 9_500,
                    reviewed: false,
                }],
            }],
        };

        let path = package_project_in(&state, &project.id, &timeline, "标题", "歌手").unwrap();

        let file_name = Path::new(&path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(
            file_name.starts_with("标题 - 歌手 - "),
            "导出文件应按 歌名-歌手-时间戳 命名: {file_name}"
        );
        assert!(file_name.ends_with(".kpkg"), "应为 .kpkg: {file_name}");
        assert!(
            Path::new(&path).starts_with(
                state.projects.lock().unwrap().get(&project.id).unwrap().work_dir()
            ),
            "未配置导出目录应落在项目 work/"
        );
        let mut archive = ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        assert!(archive.by_name("vocal.m4a").is_ok(), "成功路径应包含导唱轨");
        assert!(archive.by_name("instrumental.wav").is_ok());
        assert_eq!(
            state.projects.lock().unwrap().get(&project.id).unwrap().stage,
            Stage::Packaged
        );
        let work_dir = state
            .projects
            .lock()
            .unwrap()
            .get(&project.id)
            .unwrap()
            .work_dir();
        assert!(work_dir.join("timeline.json").exists());
    }

    #[test]
    fn package_project_omits_m4a_on_encode_failure() {
        use zip::ZipArchive;

        let (state, _tmp) = test_state();
        let project = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();
        let stems = state
            .projects
            .lock()
            .unwrap()
            .get(&project.id)
            .unwrap()
            .stems_dir();
        std::fs::write(stems.join("instrumental.wav"), b"RIFF-fake").unwrap();
        std::fs::write(stems.join("vocals.wav"), b"not-a-wav").unwrap();
        let timeline = Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 10_000,
            offset_ms: 0,
            lines: vec![],
        };

        let path = package_project_in(&state, &project.id, &timeline, "标题", "歌手").unwrap();

        let mut archive = ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        assert!(archive.by_name("vocal.m4a").is_err(), "编码失败应省略导唱轨");
        assert!(archive.by_name("instrumental.wav").is_ok());
        assert_eq!(
            state.projects.lock().unwrap().get(&project.id).unwrap().stage,
            Stage::Packaged
        );
    }

    #[test]
    fn create_with_config_persists_and_lists() {
        let (state, _tmp) = test_state();
        let dto = create_project_with_config_in(
            &state,
            Path::new("/songs/demo.mp3"),
            "标题",
            "歌手",
            "base",
        )
        .unwrap();

        assert_eq!(dto.title, "标题");
        assert_eq!(dto.model, "base");
        let list = list_projects_in(&state).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, dto.id);
        assert_eq!(list[0].title, "标题");
    }

    #[test]
    fn load_projects_rebuilds_state_from_disk() {
        let (state, _tmp) = test_state();
        let dto = create_project_with_config_in(
            &state,
            Path::new("/songs/demo.mp3"),
            "重启前",
            "歌手",
            "medium",
        )
        .unwrap();
        // 模拟进程重启：清空内存表后从磁盘恢复。
        state.projects.lock().unwrap().clear();
        assert!(list_projects_in(&state).unwrap().len() == 1, "列表应来自磁盘");

        let count = load_projects_in(&state).unwrap();
        assert_eq!(count, 1);
        let restored = lookup_project(&state, &dto.id).unwrap();
        assert_eq!(restored.title, "重启前");
    }

    #[test]
    fn update_config_writes_through() {
        let (state, _tmp) = test_state();
        let dto = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();

        let updated = update_project_config_in(&state, &dto.id, "新标题", "新歌手", "small").unwrap();

        assert_eq!(updated.title, "新标题");
        assert_eq!(updated.model, "small");
        let restored = lookup_project(&state, &dto.id).unwrap();
        assert_eq!(restored.artist, "新歌手");
        let meta = std::fs::read_to_string(restored.root.join("project.json")).unwrap();
        assert!(meta.contains("新标题"), "配置应写盘: {meta}");
    }

    #[test]
    fn update_config_renames_task_dir_to_song_and_artist() {
        let (state, _tmp) = test_state();
        let first = create_project_in(&state, Path::new("/songs/a.mp3")).unwrap();
        let first_root = lookup_project(&state, &first.id).unwrap().root;
        assert_eq!(first_root.file_name().unwrap(), "未命名 - 未知歌手");

        update_project_config_in(&state, &first.id, "退出", "夏婉安", "medium").unwrap();

        let renamed = lookup_project(&state, &first.id).unwrap().root;
        assert_eq!(renamed.file_name().unwrap(), "退出 - 夏婉安");
        assert!(renamed.is_dir(), "新目录应存在");
        assert!(!first_root.exists(), "旧目录应已改走");
        assert!(renamed.join("project.json").is_file());
        // 重启扫描后仍能按新目录恢复同一项目
        state.projects.lock().unwrap().clear();
        assert_eq!(load_projects_in(&state).unwrap(), 1);
        assert_eq!(lookup_project(&state, &first.id).unwrap().root, renamed);

        // 同歌名+歌手的另一任务重命名时自动追加序号
        let second = create_project_in(&state, Path::new("/songs/b.mp3")).unwrap();
        update_project_config_in(&state, &second.id, "退出", "夏婉安", "medium").unwrap();
        let second_root = lookup_project(&state, &second.id).unwrap().root;
        assert_eq!(second_root.file_name().unwrap(), "退出 - 夏婉安 (2)");
    }

    #[test]
    fn package_path_helpers_find_new_and_legacy_names() {
        use std::time::SystemTime;

        let (state, tmp) = test_state();
        let dto = create_project_with_config_in(
            &state,
            Path::new("/songs/demo.mp3"),
            "退出",
            "夏婉安",
            "medium",
        )
        .unwrap();
        let project = lookup_project(&state, &dto.id).unwrap();
        let work = project.work_dir();
        assert_eq!(super::package_path_for(&project), None);

        let new_pkg = work.join("退出 - 夏婉安 - 20261225-163005.kpkg");
        std::fs::write(&new_pkg, b"new").unwrap();
        assert_eq!(
            super::package_path_for(&project).as_deref(),
            Some(new_pkg.to_string_lossy().as_ref())
        );

        let export_dir = tmp.path().join("exports");
        std::fs::create_dir_all(&export_dir).unwrap();
        assert_eq!(super::package_path_in_export_dir(&project, &export_dir), None);
        // 旧命名 `<id>.kpkg` 仍可识别；存在新命名包时优先新命名（即使旧包 mtime 更晚）。
        let legacy = export_dir.join(format!("{}.kpkg", dto.id));
        std::fs::write(&legacy, b"legacy").unwrap();
        assert_eq!(
            super::package_path_in_export_dir(&project, &export_dir).as_deref(),
            Some(legacy.to_string_lossy().as_ref())
        );
        let exported = export_dir.join("退出 - 夏婉安 - 20261225-163005.kpkg");
        std::fs::write(&exported, b"exported").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&legacy)
            .unwrap()
            .set_modified(SystemTime::now() + std::time::Duration::from_secs(60))
            .unwrap();
        assert_eq!(
            super::package_path_in_export_dir(&project, &export_dir).as_deref(),
            Some(exported.to_string_lossy().as_ref())
        );
    }

    #[test]
    fn delete_project_removes_dir_and_state() {
        let (state, _tmp) = test_state();
        let dto = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();
        let root = lookup_project(&state, &dto.id).unwrap().root;
        assert!(root.is_dir());

        delete_project_in(&state, &dto.id).unwrap();

        assert!(!root.exists(), "项目目录应被删除");
        assert!(lookup_project(&state, &dto.id).is_err(), "内存表应移除");
    }

    #[test]
    fn get_timeline_reads_saved_json() {
        use crate::domain::timeline::LyricWord;

        let (state, _tmp) = test_state();
        let dto = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();
        let timeline = Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 10_000,
            offset_ms: -120,
            lines: vec![crate::domain::timeline::LyricLine {
                id: "l1".into(),
                start_ms: 1_000,
                end_ms: 2_000,
                text: "歌".into(),
                words: vec![LyricWord {
                    text: "歌".into(),
                    start_ms: 1_000,
                    end_ms: 2_000,
                    reviewed: false,
                }],
            }],
        };
        save_timeline_in(&state, &dto.id, &timeline).unwrap();

        let loaded = get_timeline_in(&state, &dto.id).unwrap();
        assert_eq!(loaded.offset_ms, -120);
        assert_eq!(loaded.lines[0].text, "歌");
    }

    #[test]
    fn project_dto_serializes_camel_case_stage() {
        let dto = ProjectDto {
            id: "p1".into(),
            stage: Stage::Reviewing,
            source: "x.mp3".into(),
            title: "标题".into(),
            artist: "歌手".into(),
            model: "medium".into(),
            created_at_ms: 1,
            duration_ms: None,
            package_path: None,
            vocal_path: None,
            instrumental_path: None,
            original_path: None,
            reused: false,
        };
        let json = serde_json::to_value(&dto).unwrap();
        assert_eq!(json["id"], "p1");
        assert_eq!(json["source"], "x.mp3");
        assert_eq!(json["stage"], "reviewing");
    }

    fn make_settings(workspace: &Path) -> crate::domain::settings::Settings {
        crate::domain::settings::Settings {
            workspace_dir: workspace.to_path_buf(),
            ..Default::default()
        }
    }

    #[test]
    fn package_respects_export_dir_from_settings() {
        let (state, tmp) = test_state();
        let project = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();
        let stems = state
            .projects
            .lock()
            .unwrap()
            .get(&project.id)
            .unwrap()
            .stems_dir();
        std::fs::write(stems.join("instrumental.wav"), b"RIFF-fake").unwrap();
        let export_dir = tmp.path().join("exports");
        state.settings.lock().unwrap().export_dir = Some(export_dir.clone());
        let timeline = Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 10_000,
            offset_ms: 0,
            lines: vec![],
        };

        let path = package_project_in(&state, &project.id, &timeline, "标题", "歌手").unwrap();

        assert!(
            Path::new(&path).starts_with(&export_dir),
            "包应写到 exportDir: {path}"
        );
        let file_name = Path::new(&path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(
            file_name.starts_with("标题 - 歌手 - "),
            "导出文件名应带歌名与歌手: {file_name}"
        );
        assert!(Path::new(&path).exists());
    }

    #[test]
    fn update_settings_without_workspace_change_saves_immediately() {
        let (state, tmp) = test_state();
        let mut new = make_settings(tmp.path());
        new.default_model = "small".into();
        new.export_dir = Some(PathBuf::from("/exports"));

        let result = update_settings_in(&state, new).unwrap();

        assert!(!result.needs_migration, "工作目录未变不应要求迁移");
        assert_eq!(state.settings.lock().unwrap().default_model, "small");
        let saved = crate::domain::settings::Settings::load(&state.settings_path).unwrap();
        assert_eq!(saved.default_model, "small");
        assert_eq!(saved.export_dir, Some(PathBuf::from("/exports")));
    }

    #[test]
    fn update_settings_with_workspace_change_returns_preview_without_applying() {
        let (state, tmp) = test_state();
        create_project_in(&state, Path::new("/songs/a.mp3")).unwrap();
        create_project_in(&state, Path::new("/songs/b.mp3")).unwrap();
        let new_workspace = tmp.path().join("moved");
        let new = make_settings(&new_workspace);

        let result = update_settings_in(&state, new).unwrap();

        assert!(result.needs_migration, "工作目录变化应要求迁移");
        assert_eq!(result.affected, 2, "应统计受影响任务数");
        assert_eq!(state.workspace(), tmp.path(), "预览阶段不应改工作目录");
        assert_eq!(
            state.settings.lock().unwrap().default_model,
            "medium",
            "预览阶段不应落盘新设置"
        );
    }

    #[test]
    fn confirm_migration_moves_projects_and_updates_workspace() {
        let (state, tmp) = test_state();
        let dto = create_project_in(&state, Path::new("/songs/a.mp3")).unwrap();
        let old_root = lookup_project(&state, &dto.id).unwrap().root;
        assert!(old_root.exists());
        let dir_name = old_root.file_name().unwrap().to_os_string();
        let new_workspace = tmp.path().join("moved");
        let new = make_settings(&new_workspace);
        update_settings_in(&state, new).unwrap();

        confirm_migration_in(&state, make_settings(&new_workspace)).unwrap();

        assert_eq!(state.workspace(), new_workspace);
        assert!(!old_root.exists(), "旧项目目录应已移走");
        let new_root = new_workspace.join("projects").join(&dir_name);
        assert!(new_root.exists(), "项目目录应保持原名出现在新工作目录");
        assert!(state.settings_path.is_file(), "迁移后 settings.json 必须是文件");
        let saved = crate::domain::settings::Settings::load(&state.settings_path).unwrap();
        assert_eq!(saved.workspace_dir, new_workspace);
        assert_eq!(
            state.projects.lock().unwrap().get(&dto.id).unwrap().root,
            new_root,
            "内存表项目路径应更新"
        );
    }

    #[test]
    fn confirm_migration_rolls_back_on_failure() {
        let (state, tmp) = test_state();
        let dto = create_project_in(&state, Path::new("/songs/a.mp3")).unwrap();
        let old_root = lookup_project(&state, &dto.id).unwrap().root;
        state.settings.lock().unwrap().default_model = "small".into();
        let new_workspace = tmp.path().join("moved");
        // 制造迁移失败：目标 projects 路径被一个文件占据，无法建目录。
        std::fs::create_dir_all(&new_workspace).unwrap();
        std::fs::write(new_workspace.join("projects"), "blocker").unwrap();

        let mut new = make_settings(&new_workspace);
        new.default_model = "large-v3".into();
        let result = confirm_migration_in(&state, new);

        assert!(result.is_err(), "目标被占用应迁移失败");
        assert_eq!(state.workspace(), tmp.path(), "失败后工作目录应保持旧值");
        assert!(old_root.exists(), "失败后旧项目目录应仍在");
        let settings = state.settings.lock().unwrap();
        assert_eq!(settings.workspace_dir, tmp.path(), "失败后工作目录设置应保持旧值");
        assert_eq!(settings.default_model, "small", "失败后其他设置项也应完整保留");
    }

    #[test]
    fn move_dir_tree_falls_back_to_copy_on_cross_device_link() {
        let tmp = std::env::temp_dir().join(format!("karaoke-exdev-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let from = tmp.join("from");
        let to = tmp.join("to");
        std::fs::create_dir_all(from.join("nested")).unwrap();
        std::fs::write(from.join("root.txt"), b"root").unwrap();
        std::fs::write(from.join("nested/child.txt"), b"child").unwrap();

        // 模拟 EXDEV（os error 18）：同卷 rename 不允许跨文件系统。
        let exdev = |_: &Path, _: &Path| Err(std::io::Error::from_raw_os_error(18));
        super::move_dir_tree_with(&from, &to, exdev).unwrap();

        assert!(!from.exists(), "跨卷搬移成功后源目录应删除");
        assert_eq!(std::fs::read(to.join("root.txt")).unwrap(), b"root");
        assert_eq!(std::fs::read(to.join("nested/child.txt")).unwrap(), b"child");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn original_audio_path_prefers_decoded_wav_and_falls_back_to_source() {
        let (state, tmp) = test_state();
        let source = tmp.path().join("song.flac");
        std::fs::write(&source, b"fake-flac").unwrap();
        let dto = create_project_in(&state, &source).unwrap();
        let project = state.projects.lock().unwrap().get(&dto.id).unwrap().clone();
        // 未解码时回退到原始音频文件。
        assert_eq!(super::original_audio_path(&project).as_deref(), Some(source.to_str().unwrap()));

        let input_wav = project.work_dir().join("input.wav");
        std::fs::write(&input_wav, b"RIFF").unwrap();
        assert_eq!(
            super::original_audio_path(&project).as_deref(),
            Some(input_wav.to_str().unwrap()),
            "解码后应优先播放原曲无损 WAV"
        );
    }

    #[test]
    fn begin_running_rejects_duplicate_and_releases_on_drop() {
        let (state, _tmp) = test_state();
        let guard = super::begin_running(&state, "p1").unwrap();
        assert!(
            super::begin_running(&state, "p1").is_err(),
            "同一任务不可并行跑两套解析"
        );
        // 不同任务互不影响
        let other = super::begin_running(&state, "p2").unwrap();
        drop(other);
        drop(guard);
        assert!(
            super::begin_running(&state, "p1").is_ok(),
            "结束后应释放占位"
        );
    }

    #[test]
    fn create_reuses_existing_task_when_song_and_source_match() {
        let (state, tmp) = test_state();
        let audio_dir = tmp.path().join("audio");
        std::fs::create_dir_all(&audio_dir).unwrap();
        let source = audio_dir.join("退出.mp3");
        std::fs::write(&source, b"original-mix").unwrap();

        let first =
            create_project_with_config_in(&state, &source, "退出", "夏婉安", "medium").unwrap();
        assert!(!first.reused);
        let second =
            create_project_with_config_in(&state, &source, "退出", "夏婉安", "large-v3").unwrap();
        assert!(second.reused, "同名同歌手同源应复用已有任务");
        assert_eq!(second.id, first.id);
        assert_eq!(second.stage, first.stage);
        assert_eq!(state.projects.lock().unwrap().len(), 1, "不应新建任务目录");
        assert_eq!(
            lookup_project(&state, &first.id)
                .unwrap()
                .root
                .file_name()
                .unwrap(),
            "退出 - 夏婉安"
        );

        // 同名同歌手但不同音源 → 新建，目录追加 (2)
        let other = audio_dir.join("退出-伴奏版.mp3");
        std::fs::write(&other, b"another-version").unwrap();
        let third =
            create_project_with_config_in(&state, &other, "退出", "夏婉安", "medium").unwrap();
        assert!(!third.reused);
        assert_ne!(third.id, first.id);
        assert_eq!(
            lookup_project(&state, &third.id)
                .unwrap()
                .root
                .file_name()
                .unwrap(),
            "退出 - 夏婉安 (2)"
        );

        // 不同歌名、同源 → 新建
        let fourth =
            create_project_with_config_in(&state, &source, "退出(现场)", "夏婉安", "medium").unwrap();
        assert!(!fourth.reused);
        assert_ne!(fourth.id, first.id);
    }

    #[test]
    fn decode_split_reuses_ready_input_and_stems() {
        use hound::{SampleFormat, WavSpec, WavWriter};

        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("song.wav");
        std::fs::write(&source, b"not-a-real-audio").unwrap();
        let work = tmp.path().join("project/work");
        let stems = tmp.path().join("project/stems");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&stems).unwrap();

        let input_wav = work.join("input.wav");
        let spec = WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        };
        let mut writer = WavWriter::create(&input_wav, spec).unwrap();
        for _ in 0..44_100 {
            writer.write_sample(0.1f32).unwrap();
        }
        writer.finalize().unwrap();
        reuse::mark_input_ready(&source, &work).unwrap();

        std::fs::write(stems.join("vocals.wav"), b"v").unwrap();
        std::fs::write(stems.join("instrumental.wav"), b"i").unwrap();
        reuse::mark_stems_ready(&work, &stems).unwrap();
        let input_bytes = std::fs::read(&input_wav).unwrap();

        // 若未短路会尝试解码非音频 source（必然失败）并加载 Demucs 模型。
        let result = decode_split_blocking(source, work.clone(), stems.clone()).unwrap();

        assert_eq!(result.duration_ms, 1_000);
        assert!(result.vocals_path.ends_with("vocals.wav"));
        assert!(result.instrumental_path.ends_with("instrumental.wav"));
        assert_eq!(
            std::fs::read(&input_wav).unwrap(),
            input_bytes,
            "已解码的 input.wav 不应被重写"
        );
    }

    #[test]
    fn transcribe_blocking_reuses_existing_timeline_without_model() {
        use crate::domain::timeline::{LyricLine, LyricWord};

        let tmp = tempfile::tempdir().unwrap();
        let work = tmp.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        let wav = work.join("input.wav");
        std::fs::write(&wav, b"wav-bytes").unwrap();
        let timeline = Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 5_000,
            offset_ms: 0,
            lines: vec![LyricLine {
                id: "l1".into(),
                start_ms: 1_000,
                end_ms: 2_000,
                text: "你好".into(),
                words: vec![LyricWord {
                    text: "你好".into(),
                    start_ms: 1_000,
                    end_ms: 2_000,
                    reviewed: true,
                }],
            }],
        };
        super::write_timeline(&timeline, &work).unwrap();
        reuse::mark_transcribed(&wav, &work, "medium").unwrap();

        let cache = tmp.path().join("empty-models");
        let loaded =
            transcribe_blocking(wav, work, cache.clone(), "medium".into()).unwrap();

        assert_eq!(loaded, timeline, "应原样复用既有（含审核）时间轴");
        assert!(!cache.exists(), "复用不应触发模型解析/下载");
    }

    #[test]
    fn transcribe_blocking_realigns_existing_timeline_when_reference_added() {
        use crate::domain::timeline::{LyricLine, LyricWord};

        let tmp = tempfile::tempdir().unwrap();
        let work = tmp.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        let wav = work.join("input.wav");
        std::fs::write(&wav, b"wav-bytes").unwrap();
        let timeline = Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 10_000,
            offset_ms: 0,
            lines: vec![LyricLine {
                id: "l1".into(),
                start_ms: 1_000,
                end_ms: 3_000,
                text: "從靠近走到結局告別的話不消停".into(),
                words: "從靠近走到結局告別的話不消停"
                    .chars()
                    .enumerate()
                    .map(|(i, c)| LyricWord {
                        text: c.to_string(),
                        start_ms: 1_000 + i as u64 * 100,
                        end_ms: 1_000 + (i as u64 + 1) * 100,
                        reviewed: false,
                    })
                    .collect(),
            }],
        };
        super::write_timeline(&timeline, &work).unwrap();
        reuse::mark_transcribed(&wav, &work, "medium").unwrap();
        // 参考歌词在转录记录之后才出现：应只做对齐，不重跑 Whisper/模型。
        std::fs::write(
            work.join("reference-lyrics.txt"),
            "从靠近走到结局告别的话不想听\n",
        )
        .unwrap();

        let cache = tmp.path().join("empty-models");
        let aligned = transcribe_blocking(
            wav.clone(),
            work.clone(),
            cache.clone(),
            "medium".into(),
        )
        .unwrap();

        assert_eq!(aligned.lines[0].text, "从靠近走到结局告别的话不想听");
        assert!(!cache.exists(), "重对齐不应触发模型解析/下载");

        // 对齐结果与参考歌词已记录：再次调用直接复用，不再重算
        let again = transcribe_blocking(wav, work, cache, "medium".into()).unwrap();
        assert_eq!(again, aligned);
    }

    #[test]
    fn package_reuses_fresh_vocal_m4a_without_reencoding() {
        use zip::ZipArchive;

        let (state, _tmp) = test_state();
        let project = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();
        let stored = lookup_project(&state, &project.id).unwrap();
        let stems = stored.stems_dir();
        let work = stored.work_dir();
        std::fs::write(stems.join("instrumental.wav"), b"RIFF-fake").unwrap();
        std::fs::write(stems.join("vocals.wav"), b"raw-vocals").unwrap();
        std::fs::write(work.join("vocal.m4a"), b"PRESET-M4A").unwrap();

        let timeline = Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 10_000,
            offset_ms: 0,
            lines: vec![],
        };
        let path = package_project_in(&state, &project.id, &timeline, "标题", "歌手").unwrap();

        let mut archive = ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let mut entry = archive.by_name("vocal.m4a").unwrap();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).unwrap();
        assert_eq!(
            bytes, b"PRESET-M4A",
            "vocals.wav 未更新时应复用已编码的 vocal.m4a，而不是重跑 ffmpeg"
        );
    }
}
