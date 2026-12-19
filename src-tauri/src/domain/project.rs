use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::domain::job::Stage;
use crate::error::AppResult;

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug)]
pub struct Project {
    pub id: String,
    pub root: PathBuf,
    pub source: PathBuf,
    pub stage: Stage,
}

impl Project {
    /// 创建一个新项目目录：`base_dir/projects/<id>/{stems,work}`。
    /// source 仅记录路径，不复制文件。
    pub fn create(base_dir: &Path, source: &Path) -> AppResult<Project> {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let seq = ID_COUNTER.fetch_add(1, Ordering::SeqCst);
        let id = format!("{ts:x}-{:x}", seq);
        let root = base_dir.join("projects").join(&id);
        std::fs::create_dir_all(root.join("stems"))?;
        std::fs::create_dir_all(root.join("work"))?;
        Ok(Project {
            id,
            root,
            source: source.to_path_buf(),
            stage: Stage::Draft,
        })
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
