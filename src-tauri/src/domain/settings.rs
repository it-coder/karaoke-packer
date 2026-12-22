use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// 全局设置：落盘为应用配置目录下的 settings.json。
/// 字段缺失或损坏时回退默认值，保证首次启动与旧配置可用。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// 项目数据根目录（projects/ 与模型缓存 models/ 的父目录）。
    pub workspace_dir: PathBuf,
    /// 新建任务时模型下拉的预填值。
    pub default_model: String,
    /// .kpkg 输出目录；None = 沿用项目 work/ 目录。
    pub export_dir: Option<PathBuf>,
    /// 导唱编码用 ffmpeg 路径；None = 用系统 PATH。
    pub ffmpeg_path: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            workspace_dir: std::env::temp_dir().join("karaoke-packer"),
            default_model: "medium".to_string(),
            export_dir: None,
            ffmpeg_path: None,
        }
    }
}

impl Settings {
    /// 从配置目录读取 settings.json；文件缺失或损坏时返回默认值。
    pub fn load(config_dir: &Path) -> AppResult<Self> {
        let path = config_dir.join("settings.json");
        let json = match std::fs::read_to_string(&path) {
            Ok(json) => json,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        Ok(serde_json::from_str(&json).unwrap_or_else(|_| Self::default()))
    }

    /// 写入配置目录（自动建目录）。
    pub fn save(&self, config_dir: &Path) -> AppResult<()> {
        std::fs::create_dir_all(config_dir)?;
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| AppError::Validation(format!("序列化设置失败: {e}")))?;
        std::fs::write(config_dir.join("settings.json"), json)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn write_settings(dir: &Path, json: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("settings.json"), json).unwrap();
    }

    #[test]
    fn default_settings_use_expected_values() {
        let s = Settings::default();
        assert_eq!(s.default_model, "medium");
        assert_eq!(s.export_dir, None);
        assert_eq!(s.ffmpeg_path, None);
        assert!(s.workspace_dir.ends_with("karaoke-packer"));
    }

    #[test]
    fn load_missing_file_returns_default() {
        let tmp = tempfile::tempdir().unwrap();
        let s = Settings::load(tmp.path()).unwrap();
        assert_eq!(s.default_model, "medium");
        assert_eq!(s.export_dir, None);
    }

    #[test]
    fn save_then_load_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = Settings::default();
        s.default_model = "base".into();
        s.export_dir = Some(PathBuf::from("/exports"));
        s.ffmpeg_path = Some(PathBuf::from("/usr/bin/ffmpeg"));
        s.save(tmp.path()).unwrap();

        let loaded = Settings::load(tmp.path()).unwrap();
        assert_eq!(loaded.workspace_dir, s.workspace_dir);
        assert_eq!(loaded.default_model, "base");
        assert_eq!(loaded.export_dir, Some(PathBuf::from("/exports")));
        assert_eq!(loaded.ffmpeg_path, Some(PathBuf::from("/usr/bin/ffmpeg")));
    }

    #[test]
    fn load_partial_json_fills_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        write_settings(tmp.path(), r#"{"defaultModel":"small"}"#);
        let s = Settings::load(tmp.path()).unwrap();
        assert_eq!(s.default_model, "small");
        assert_eq!(s.export_dir, None, "缺字段应回退默认值");
        assert_eq!(s.ffmpeg_path, None);
    }

    #[test]
    fn load_corrupt_json_returns_default() {
        let tmp = tempfile::tempdir().unwrap();
        write_settings(tmp.path(), "not-json");
        let s = Settings::load(tmp.path()).unwrap();
        assert_eq!(s.default_model, "medium", "损坏文件应回退默认值");
    }
}
