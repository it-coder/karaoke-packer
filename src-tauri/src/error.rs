use std::io;

use thiserror::Error;

use crate::domain::job::Stage;

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("invalid project: {0}")]
    InvalidProject(String),
    #[error("invalid stage transition: {from:?} -> {to:?}")]
    InvalidStage { from: Stage, to: Stage },
    #[error("validation failed: {0}")]
    Validation(String),
    #[error("io error: {0}")]
    Io(#[from] io::Error),
    #[error("split failed: {0}")]
    Split(String),
    #[error("transcribe failed: {0}")]
    Transcribe(String),
    #[error("package failed: {0}")]
    Package(String),
}

impl From<AppError> for String {
    fn from(err: AppError) -> Self {
        err.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_display_includes_context() {
        let err = AppError::InvalidProject("no source file".to_string());
        let displayed = format!("{err}");
        assert!(
            displayed.contains("no source file"),
            "display 缺少上下文: {displayed}"
        );

        let as_string: String = err.into();
        assert!(
            as_string.contains("no source file"),
            "Into<String> 缺少上下文: {as_string}"
        );

        let stage_err = AppError::InvalidStage {
            from: Stage::Draft,
            to: Stage::Reviewing,
        };
        let stage_displayed = format!("{stage_err}");
        assert!(
            stage_displayed.contains("Draft") && stage_displayed.contains("Reviewing"),
            "阶段上下文缺失: {stage_displayed}"
        );
    }
}
