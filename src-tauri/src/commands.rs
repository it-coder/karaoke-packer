use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

use crate::domain::job::Stage;
use crate::domain::project::Project;
use crate::error::{AppError, AppResult};
use crate::pipeline::decode::decode_to_wav;
use crate::pipeline::split::{DemucsSplitter, SplitResultDto, Splitter};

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

#[tauri::command]
pub fn create_project(source: String, state: tauri::State<'_, AppState>) -> Result<ProjectDto, String> {
    create_project_in(&state, Path::new(&source)).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn decode_and_split(
    project_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<SplitResultDto, String> {
    // 持锁期间仅克隆路径，随后立刻释放，长任务在 blocking 线程执行。
    let project = lookup_project(&state, &project_id).map_err(|e| e.to_string())?;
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
    fn lookup_unknown_project_is_rejected() {
        let (state, _tmp) = test_state();
        let result = lookup_project(&state, "does-not-exist");
        assert!(result.is_err(), "未知 project_id 应返回 Err");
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
