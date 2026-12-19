use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{AppError, AppResult};

/// ggml 模型在 HuggingFace 仓库中的固定前缀。
const HF_MODEL_BASE: &str =
    "https://huggingface.co/ggerganov/whisper.cpp/resolve/main";

/// Whisper 模型来源配置：要么显式给定本地文件，要么按名字从 HuggingFace 缓存解析。
#[derive(Clone, Debug)]
pub struct ModelConfig {
    pub name: String,
    pub path: Option<PathBuf>,
}

impl ModelConfig {
    /// 按模型名（如 `base` / `medium`）构造，走 HuggingFace 缓存。
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            path: None,
        }
    }

    /// 使用本地模型文件，完全跳过下载。
    pub fn with_path(name: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Self {
            name: name.into(),
            path: Some(path.into()),
        }
    }
}

/// 缓存文件名：`ggml-<name>.bin`。
pub fn model_file_name(name: &str) -> String {
    format!("ggml-{name}.bin")
}

/// HuggingFace 下载 URL 模板。
pub fn huggingface_url(name: &str) -> String {
    format!("{HF_MODEL_BASE}/{}", model_file_name(name))
}

/// 解析模型文件路径：显式路径优先；否则下载到 `<cache>/ggml-<name>.bin`。
///
/// 下载先写进程唯一的 `.part` 临时文件，成功后再 rename，避免中断留下半文件。
pub fn resolve_model(config: &ModelConfig, cache_dir: &Path) -> AppResult<PathBuf> {
    if let Some(explicit) = &config.path {
        if explicit.is_file() {
            return Ok(explicit.clone());
        }
        return Err(AppError::Transcribe(format!(
            "指定的模型文件不存在: {}",
            explicit.display()
        )));
    }

    let file_name = model_file_name(&config.name);
    let target = cache_dir.join(&file_name);
    if target.is_file() {
        return Ok(target);
    }

    fs::create_dir_all(cache_dir)?;
    let url = huggingface_url(&config.name);
    let mut response = reqwest::blocking::get(&url)
        .and_then(|r| r.error_for_status())
        .map_err(|e| AppError::Transcribe(format!("下载模型 {url} 失败: {e}")))?;

    let tmp = cache_dir.join(format!(".{file_name}.{}.part", std::process::id()));
    {
        let mut file = fs::File::create(&tmp)?;
        std::io::copy(&mut response, &mut file)?;
    }
    fs::rename(&tmp, &target)?;
    Ok(target)
}

#[cfg(test)]
mod resolve_model_tests {
    use super::*;

    #[test]
    fn explicit_path_skips_download() {
        let tmp = tempfile::tempdir().unwrap();
        let model = tmp.path().join("my-model.bin");
        std::fs::write(&model, b"fake-model-bytes").unwrap();
        // 故意给出一个不存在、也不应被创建的缓存目录，证明不会走下载分支。
        let cache = tmp.path().join("unused-cache");
        let config = ModelConfig {
            name: "does-not-exist-online".into(),
            path: Some(model.clone()),
        };

        let resolved = resolve_model(&config, &cache).unwrap();

        assert_eq!(resolved, model, "应原样返回显式指定的本地路径");
        assert!(!cache.exists(), "显式路径不应触发下载或创建缓存目录");
    }

    #[test]
    fn cached_model_skips_download() {
        let tmp = tempfile::tempdir().unwrap();
        let config = ModelConfig::new("does-not-exist-online");
        let cached = tmp.path().join(model_file_name(&config.name));
        std::fs::write(&cached, b"cached-bytes").unwrap();

        let resolved = resolve_model(&config, tmp.path()).unwrap();

        assert_eq!(resolved, cached, "缓存命中应直接返回，不联网");
    }

    #[test]
    fn huggingface_url_template() {
        assert_eq!(
            huggingface_url("medium"),
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-medium.bin"
        );
    }
}
