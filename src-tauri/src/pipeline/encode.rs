use std::path::Path;
use std::process::Command;

use crate::error::{AppError, AppResult};

/// 用系统 PATH 里的 ffmpeg 编码（向后兼容入口）。
pub fn encode_m4a(vocals_wav: &Path, out: &Path) -> AppResult<()> {
    encode_m4a_with(vocals_wav, out, None)
}

/// 用 ffmpeg 把 vocals.wav 编成 AAC/m4a 导唱轨。
/// `ffmpeg` 为 Some 时用指定路径，None 时用系统 PATH。
/// ffmpeg 缺失或编码失败均以 `AppError::Package` 返回，附带 stderr。
pub fn encode_m4a_with(vocals_wav: &Path, out: &Path, ffmpeg: Option<&Path>) -> AppResult<()> {
    let program = ffmpeg.unwrap_or_else(|| Path::new("ffmpeg"));
    match Command::new(program).arg("-version").output() {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            return Err(AppError::Package(format!(
                "ffmpeg 不可用: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )))
        }
        Err(err) => {
            return Err(AppError::Package(format!(
                "ffmpeg 不可用（请安装 ffmpeg 并加入 PATH）: {err}"
            )))
        }
    }

    let src = vocals_wav.to_string_lossy();
    let dst = out.to_string_lossy();
    let output = Command::new(program)
        .args([
            "-y",
            "-loglevel",
            "error",
            "-i",
            src.as_ref(),
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            dst.as_ref(),
        ])
        .output()
        .map_err(|err| AppError::Package(format!("启动 ffmpeg 失败: {err}")))?;
    if !output.status.success() {
        return Err(AppError::Package(format!(
            "ffmpeg 编码失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use hound::{SampleFormat, WavSpec, WavWriter};

    #[test]
    fn encode_m4a_creates_file() {
        // ffmpeg 不可用时跳过（不算失败）。
        match Command::new("ffmpeg").arg("-version").output() {
            Ok(output) if output.status.success() => {}
            _ => return,
        }

        let tmp = tempfile::tempdir().unwrap();
        let wav = tmp.path().join("vocals.wav");
        let spec = WavSpec {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        };
        let mut writer = WavWriter::create(&wav, spec).unwrap();
        for _ in 0..4_410 {
            writer.write_sample(0.0f32).unwrap();
            writer.write_sample(0.0f32).unwrap();
        }
        writer.finalize().unwrap();

        let out = tmp.path().join("vocal.m4a");
        crate::pipeline::encode::encode_m4a(&wav, &out).unwrap();

        assert!(out.exists(), "应生成 vocal.m4a");
        assert!(std::fs::metadata(&out).unwrap().len() > 0, "m4a 不应为空");
    }

    #[test]
    fn encode_m4a_with_explicit_ffmpeg_path_uses_it() {
        // 显式指向不存在的 ffmpeg 应报错，证明用的是传入路径而非系统 PATH。
        let tmp = tempfile::tempdir().unwrap();
        let err = crate::pipeline::encode::encode_m4a_with(
            std::path::Path::new("/nonexistent/vocals.wav"),
            &tmp.path().join("vocal.m4a"),
            Some(std::path::Path::new("/nonexistent/ffmpeg")),
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("ffmpeg"),
            "应报告 ffmpeg 相关错误: {err}"
        );
    }

    #[test]
    fn encode_m4a_reports_ffmpeg_failure() {
        match Command::new("ffmpeg").arg("-version").output() {
            Ok(output) if output.status.success() => {}
            _ => return,
        }

        let tmp = tempfile::tempdir().unwrap();
        let err = crate::pipeline::encode::encode_m4a(
            std::path::Path::new("/nonexistent/vocals.wav"),
            &tmp.path().join("vocal.m4a"),
        )
        .unwrap_err();
        assert!(err.to_string().contains("ffmpeg 编码失败"));
    }
}
