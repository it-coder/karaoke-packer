use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

use crate::domain::job::Stage;
use crate::domain::project::Project;
use crate::domain::timeline::Timeline;
use crate::error::{AppError, AppResult};
use crate::pipeline::decode::decode_to_wav;
use crate::pipeline::encode::encode_m4a;
use crate::pipeline::lyrics::tokens_to_timeline;
use crate::pipeline::package::{write_package, PackageInput};
use crate::pipeline::peaks::compute_peaks;
use crate::pipeline::split::{DemucsSplitter, SplitResultDto, Splitter};
use crate::pipeline::transcribe::{resolve_model, ModelConfig, Transcriber, WhisperTranscriber};
use crate::validation::validate;

pub struct AppState {
    pub projects: Mutex<HashMap<String, Project>>,
    pub base_dir: PathBuf,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectDto {
    pub id: String,
    pub stage: Stage,
    pub source: String,
}

fn to_dto(project: &Project) -> ProjectDto {
    ProjectDto {
        id: project.id.clone(),
        stage: project.stage,
        source: project.source.to_string_lossy().into_owned(),
    }
}

/// 核心逻辑（可单测）：创建项目并登记到状态表。
pub fn create_project_in(state: &AppState, source: &Path) -> AppResult<ProjectDto> {
    let project = Project::create(&state.base_dir, source)?;
    let dto = to_dto(&project);
    state.projects.lock().unwrap().insert(project.id.clone(), project);
    Ok(dto)
}

/// 核心逻辑（可单测）：从状态表取出项目克隆，避免在持锁期间跑长任务。
pub fn lookup_project(state: &AppState, project_id: &str) -> AppResult<Project> {
    let projects = state.projects.lock().unwrap();
    projects
        .get(project_id)
        .cloned()
        .ok_or_else(|| AppError::InvalidProject(format!("未知项目: {project_id}")))
}

fn set_stage(state: &AppState, project_id: &str, stage: Stage) {
    if let Some(project) = state.projects.lock().unwrap().get_mut(project_id) {
        project.stage = stage;
    }
}

/// 长任务核心：解码 → 分离 → 写回 stems。运行于 spawn_blocking。
fn decode_split_blocking(
    source: PathBuf,
    work_dir: PathBuf,
    stems_dir: PathBuf,
) -> AppResult<SplitResultDto> {
    let input_wav = work_dir.join("input.wav");
    decode_to_wav(&source, &input_wav, 44100, 2)?;
    let splitter = DemucsSplitter::with_default_model();
    splitter.split(&input_wav, &stems_dir)
}

/// 转写输入 WAV：按设计对分离后的人声 `stems/vocals.wav` 做识别（而非混音 `work/input.wav`）。
fn transcribe_wav_path(project: &Project) -> PathBuf {
    project.stems_dir().join("vocals.wav")
}

/// 从标准化 WAV 读取时长（毫秒），用于时间轴初稿的 durationMs。
fn wav_duration_ms(path: &Path) -> AppResult<u64> {
    let reader = hound::WavReader::open(path)
        .map_err(|e| AppError::Transcribe(format!("读取 WAV 时长失败: {e}")))?;
    let spec = reader.spec();
    let frames = reader.duration() as u64;
    Ok(((frames * 1000) + (spec.sample_rate as u64 / 2)) / spec.sample_rate as u64)
}

/// 长任务核心：解析模型 → 转写 → 归一化 → 写 timeline.json。运行于 spawn_blocking。
fn transcribe_blocking(
    wav: PathBuf,
    work_dir: PathBuf,
    cache_dir: PathBuf,
    model: String,
) -> AppResult<Timeline> {
    let duration_ms = wav_duration_ms(&wav)?;
    let config = ModelConfig::new(model);
    let model_path = resolve_model(&config, &cache_dir)?;
    let tokens = WhisperTranscriber.transcribe(&wav, &model_path)?;
    let timeline = tokens_to_timeline(tokens, duration_ms);
    let json = serde_json::to_string_pretty(&timeline)
        .map_err(|e| AppError::Transcribe(format!("序列化时间轴失败: {e}")))?;
    std::fs::write(work_dir.join("timeline.json"), json)?;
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

    let vocal_m4a = {
        let vocals_wav = stems_dir.join("vocals.wav");
        if vocals_wav.exists() {
            let out = work_dir.join("vocal.m4a");
            match encode_m4a(&vocals_wav, &out) {
                Ok(()) => Some(out),
                Err(err) => {
                    log::warn!("导唱轨编码失败，包中省略 vocal.m4a: {err}");
                    None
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
    let out = work_dir.join(format!("{project_id}.kpkg"));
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

#[tauri::command]
pub async fn decode_and_split(
    project_id: String,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<SplitResultDto, String> {
    // 持锁期间仅克隆路径，随后立刻释放，长任务在 blocking 线程执行。
    let project = lookup_project(&state, &project_id).map_err(|e| e.to_string())?;
    // 审核页通过 asset 协议播放分轨 WAV：运行时把该项目 stems 目录加入允许范围。
    if let Err(err) = tauri::Manager::asset_protocol_scope(&app).allow_directory(project.stems_dir(), true) {
        log::warn!("asset 协议放行 stems 目录失败（审核页将无法播放）: {err}");
    }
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
    let project = lookup_project(&state, &project_id).map_err(|e| e.to_string())?;
    set_stage(&state, &project_id, Stage::Transcribing);
    let work_dir = project.work_dir();
    let wav = transcribe_wav_path(&project);
    let cache_dir = state.base_dir.join("models");
    tokio::task::spawn_blocking(move || transcribe_blocking(wav, work_dir, cache_dir, model))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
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

/// 打包当前项目：校验通过后产出 `<project_id>.kpkg` 并返回路径。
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
        let state = AppState {
            projects: Mutex::new(HashMap::new()),
            base_dir: tmp.path().to_path_buf(),
        };
        (state, tmp)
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
    fn transcribe_reads_vocals_stem_not_mix() {
        let (state, _tmp) = test_state();
        let project = create_project_in(&state, Path::new("/songs/demo.mp3")).unwrap();
        let stored = lookup_project(&state, &project.id).unwrap();

        let path = transcribe_wav_path(&stored);

        assert_eq!(path, stored.stems_dir().join("vocals.wav"));
        assert_ne!(path, stored.work_dir().join("input.wav"));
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
        assert!(!work_dir.join(format!("{}.kpkg", project.id)).exists(), "不应产生包");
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

        assert!(path.ends_with(&format!("{}.kpkg", project.id)));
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
    fn project_dto_serializes_camel_case_stage() {
        let dto = ProjectDto {
            id: "p1".into(),
            stage: Stage::Reviewing,
            source: "x.mp3".into(),
        };
        let json = serde_json::to_value(&dto).unwrap();
        assert_eq!(json["id"], "p1");
        assert_eq!(json["source"], "x.mp3");
        assert_eq!(json["stage"], "reviewing");
    }
}
