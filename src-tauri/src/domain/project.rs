use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::domain::job::Stage;
use crate::domain::naming::unique_dir_name;
use crate::error::{AppError, AppResult};

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

/// 项目元数据：落盘为项目根下 project.json，供重启后重建任务列表。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMeta {
    pub id: String,
    pub source: PathBuf,
    pub stage: Stage,
    pub title: String,
    pub artist: String,
    pub model: String,
    pub created_at_ms: u128,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct Project {
    pub id: String,
    pub root: PathBuf,
    pub source: PathBuf,
    pub stage: Stage,
    pub title: String,
    pub artist: String,
    pub model: String,
    pub created_at_ms: u128,
    pub duration_ms: Option<u64>,
}

impl Project {
    /// 旧签名：默认配置创建项目（兼容既有测试与调用）。
    pub fn create(base_dir: &Path, source: &Path) -> AppResult<Project> {
        Self::create_with_config(base_dir, source, "", "", "medium")
    }

    /// 创建一个新项目目录：`base_dir/projects/<歌名> - <歌手>/{stems,work}` + project.json。
    /// 目录名由歌名与歌手生成（重名追加序号），id 仅作为稳定标识存于 project.json；
    /// source 仅记录路径，不复制文件。
    pub fn create_with_config(
        base_dir: &Path,
        source: &Path,
        title: &str,
        artist: &str,
        model: &str,
    ) -> AppResult<Project> {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let seq = ID_COUNTER.fetch_add(1, Ordering::SeqCst);
        let id = format!("{ts:x}-{:x}", seq);
        let projects_root = base_dir.join("projects");
        let dir_name = unique_dir_name(&projects_root, title, artist, None);
        let root = projects_root.join(dir_name);
        std::fs::create_dir_all(root.join("stems"))?;
        std::fs::create_dir_all(root.join("work"))?;
        let project = Project {
            id,
            root,
            source: source.to_path_buf(),
            stage: Stage::Draft,
            title: title.to_string(),
            artist: artist.to_string(),
            model: model.to_string(),
            created_at_ms: ts,
            duration_ms: None,
        };
        project.write_meta()?;
        Ok(project)
    }

    pub fn meta(&self) -> ProjectMeta {
        ProjectMeta {
            id: self.id.clone(),
            source: self.source.clone(),
            stage: self.stage,
            title: self.title.clone(),
            artist: self.artist.clone(),
            model: self.model.clone(),
            created_at_ms: self.created_at_ms,
            duration_ms: self.duration_ms,
        }
    }

    /// 把当前元数据写回 project.json（阶段变化、配置更新时调用）。
    pub fn write_meta(&self) -> AppResult<()> {
        let json = serde_json::to_string_pretty(&self.meta())
            .map_err(|e| AppError::Validation(format!("序列化项目元数据失败: {e}")))?;
        std::fs::write(self.meta_path(), json)?;
        Ok(())
    }

    fn meta_path(&self) -> PathBuf {
        self.root.join("project.json")
    }

    /// 从项目目录的 project.json 恢复项目。
    pub fn load(root: &Path) -> AppResult<Project> {
        let path = root.join("project.json");
        let json = std::fs::read_to_string(&path).map_err(|e| {
            AppError::InvalidProject(format!("读取项目元数据失败 {}: {e}", path.display()))
        })?;
        let meta: ProjectMeta = serde_json::from_str(&json).map_err(|e| {
            AppError::InvalidProject(format!("解析项目元数据失败 {}: {e}", path.display()))
        })?;
        Ok(Project {
            id: meta.id,
            root: root.to_path_buf(),
            source: meta.source,
            stage: meta.stage,
            title: meta.title,
            artist: meta.artist,
            model: meta.model,
            created_at_ms: meta.created_at_ms,
            duration_ms: meta.duration_ms,
        })
    }

    /// 扫描 base_dir/projects/*，返回按创建时间倒序的项目（含真实目录路径）；跳过损坏条目。
    /// 目录名与 project.json 中的 id 解耦，既支持新命名也兼容旧 `<id>` 目录。
    pub fn list(base_dir: &Path) -> AppResult<Vec<Project>> {
        let root = base_dir.join("projects");
        let mut items = Vec::new();
        let entries = match std::fs::read_dir(&root) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(items),
            Err(e) => return Err(e.into()),
        };
        for entry in entries {
            let entry = entry?;
            if !entry.path().is_dir() {
                continue;
            }
            match Project::load(&entry.path()) {
                Ok(project) => items.push(project),
                Err(_) => continue, // 跳过损坏/无元数据的目录
            }
        }
        items.sort_by(|a, b| b.created_at_ms.cmp(&a.created_at_ms));
        Ok(items)
    }

    pub fn stems_dir(&self) -> PathBuf {
        self.root.join("stems")
    }

    pub fn work_dir(&self) -> PathBuf {
        self.root.join("work")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn write_meta(root: &Path, id: &str, created_at_ms: u128, title: &str) {
        let meta = ProjectMeta {
            id: id.to_string(),
            source: PathBuf::from(format!("/songs/{id}.mp3")),
            stage: Stage::Draft,
            title: title.to_string(),
            artist: "歌手".to_string(),
            model: "medium".to_string(),
            created_at_ms,
            duration_ms: None,
        };
        std::fs::create_dir_all(root).unwrap();
        std::fs::write(
            root.join("project.json"),
            serde_json::to_string_pretty(&meta).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn create_with_config_writes_project_json() {
        let tmp = tempfile::tempdir().unwrap();
        let source = PathBuf::from("/songs/demo.mp3");

        let project = Project::create_with_config(
            tmp.path(),
            &source,
            "标题",
            "歌手",
            "base",
        )
        .unwrap();

        let json = std::fs::read_to_string(project.root.join("project.json")).unwrap();
        let meta: ProjectMeta = serde_json::from_str(&json).unwrap();
        assert_eq!(meta.id, project.id);
        assert_eq!(meta.title, "标题");
        assert_eq!(meta.artist, "歌手");
        assert_eq!(meta.model, "base");
        assert_eq!(meta.stage, Stage::Draft);
        assert!(meta.created_at_ms > 0);
        assert_eq!(project.root.file_name().unwrap(), "标题 - 歌手");
    }

    #[test]
    fn create_with_same_song_and_artist_uses_unique_dir_names() {
        let tmp = tempfile::tempdir().unwrap();
        let source = PathBuf::from("/songs/demo.mp3");
        let first = Project::create_with_config(tmp.path(), &source, "退出", "夏婉安", "medium").unwrap();
        let second = Project::create_with_config(tmp.path(), &source, "退出", "夏婉安", "medium").unwrap();

        assert_ne!(first.id, second.id);
        assert_eq!(first.root.file_name().unwrap(), "退出 - 夏婉安");
        assert_eq!(second.root.file_name().unwrap(), "退出 - 夏婉安 (2)");
        assert_eq!(Project::list(tmp.path()).unwrap().len(), 2);
    }

    #[test]
    fn load_restores_project_from_json() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("projects").join("p1");
        write_meta(&root, "p1", 1_000, "歌一");

        let project = Project::load(&root).unwrap();

        assert_eq!(project.id, "p1");
        assert_eq!(project.title, "歌一");
        assert_eq!(project.model, "medium");
        assert_eq!(project.source, PathBuf::from("/songs/p1.mp3"));
        assert_eq!(project.stage, Stage::Draft);
    }

    #[test]
    fn load_rejects_missing_meta() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("projects").join("p1");
        std::fs::create_dir_all(&root).unwrap();

        assert!(Project::load(&root).is_err(), "缺 project.json 应报错");
    }

    #[test]
    fn list_returns_projects_sorted_by_created_at_desc() {
        let tmp = tempfile::tempdir().unwrap();
        let projects = tmp.path().join("projects");
        write_meta(&projects.join("old"), "old", 1_000, "旧歌");
        write_meta(&projects.join("new"), "new", 2_000, "新歌");
        // 损坏条目应被跳过
        std::fs::create_dir_all(projects.join("broken")).unwrap();
        std::fs::write(projects.join("broken").join("project.json"), "not-json").unwrap();

        let list = Project::list(tmp.path()).unwrap();

        assert_eq!(list.len(), 2, "损坏条目应被跳过");
        assert_eq!(list[0].id, "new");
        assert_eq!(list[1].id, "old");
    }

    #[test]
    fn write_meta_persists_stage_and_config() {
        let tmp = tempfile::tempdir().unwrap();
        let mut project =
            Project::create_with_config(tmp.path(), Path::new("/songs/d.mp3"), "t", "a", "m").unwrap();
        project.stage = Stage::Reviewing;
        project.title = "改后".to_string();

        project.write_meta().unwrap();

        let restored = Project::load(&project.root).unwrap();
        assert_eq!(restored.stage, Stage::Reviewing);
        assert_eq!(restored.title, "改后");
    }

    #[test]
    fn create_makes_expected_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        let source = PathBuf::from("/some/song.mp3");

        let project = Project::create(base, &source).unwrap();

        assert!(!project.id.is_empty(), "id 不应为空");
        assert_eq!(project.source, source, "source 应原样记录");
        assert!(project.root.join("stems").is_dir(), "stems 目录应存在");
        assert!(project.root.join("work").is_dir(), "work 目录应存在");
        assert_eq!(project.stems_dir(), project.root.join("stems"));
        assert_eq!(project.work_dir(), project.root.join("work"));
    }
}
