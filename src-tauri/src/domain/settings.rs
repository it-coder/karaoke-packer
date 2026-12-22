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

/// 兼容历史误把 settings.json 建成目录的旧安装：定位到内层真正的配置文件。
fn resolve_settings_file(path: &Path) -> PathBuf {
    if path.is_dir() {
        let nested = path.join("settings.json");
        if nested.is_file() {
            return nested;
        }
    }
    path.to_path_buf()
}

impl Settings {
    /// 从 settings.json 文件路径读取；文件缺失、是目录或内容损坏时返回默认值。
    pub fn load(path: &Path) -> AppResult<Self> {
        let path = resolve_settings_file(path);
        let json = match std::fs::read_to_string(&path) {
            Ok(json) => json,
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    || e.kind() == std::io::ErrorKind::IsADirectory =>
            {
                return Ok(Self::default())
            }
            Err(e) => return Err(e.into()),
        };
        Ok(serde_json::from_str(&json).unwrap_or_else(|_| Self::default()))
    }

    /// 写入 settings.json 文件（自动建父目录）。
    pub fn save(&self, path: &Path) -> AppResult<()> {
        let path = resolve_settings_file(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| AppError::Validation(format!("序列化设置失败: {e}")))?;
        std::fs::write(path, json)?;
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
        let s = Settings::load(&tmp.path().join("settings.json")).unwrap();
        assert_eq!(s.default_model, "medium");
        assert_eq!(s.export_dir, None);
    }

    #[test]
    fn save_then_load_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("settings.json");
        let mut s = Settings::default();
        s.default_model = "base".into();
        s.export_dir = Some(PathBuf::from("/exports"));
        s.ffmpeg_path = Some(PathBuf::from("/usr/bin/ffmpeg"));
        s.save(&path).unwrap();

        assert!(path.is_file());
        let loaded = Settings::load(&path).unwrap();
        assert_eq!(loaded.workspace_dir, s.workspace_dir);
        assert_eq!(loaded.default_model, "base");
        assert_eq!(loaded.export_dir, Some(PathBuf::from("/exports")));
        assert_eq!(loaded.ffmpeg_path, Some(PathBuf::from("/usr/bin/ffmpeg")));
    }

    #[test]
    fn load_partial_json_fills_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        write_settings(tmp.path(), r#"{"defaultModel":"small"}"#);
        let s = Settings::load(&tmp.path().join("settings.json")).unwrap();
        assert_eq!(s.default_model, "small");
        assert_eq!(s.export_dir, None, "缺字段应回退默认值");
        assert_eq!(s.ffmpeg_path, None);
    }

    #[test]
    fn load_corrupt_json_returns_default() {
        let tmp = tempfile::tempdir().unwrap();
        write_settings(tmp.path(), "not-json");
        let s = Settings::load(&tmp.path().join("settings.json")).unwrap();
        assert_eq!(s.default_model, "medium", "损坏文件应回退默认值");
    }

    #[test]
    fn load_directory_without_nested_file_returns_default() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("settings.json");
        std::fs::create_dir_all(&path).unwrap();
        let s = Settings::load(&path).unwrap();
        assert_eq!(s.default_model, "medium", "settings.json 是目录时不应崩溃");
    }

    #[test]
    fn load_recovers_legacy_nested_settings_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("settings.json");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("settings.json"), r#"{"defaultModel":"small"}"#).unwrap();
        let s = Settings::load(&path).unwrap();
        assert_eq!(s.default_model, "small", "应兼容旧版误建的嵌套配置");
    }
}
