//! WAV 波形峰值：后端预计算稀疏 peaks，前端不解码大文件。

use std::path::Path;

use hound::{SampleFormat, WavReader};

use crate::error::{AppError, AppResult};

fn read_error(e: hound::Error) -> AppError {
    AppError::Validation(format!("读取 WAV 失败: {e}"))
}

/// 稀疏波形峰值：按 `sample_rate / per_second` 帧分桶，取桶内 `max(abs(sample))`。
/// 多声道样本交错存放，跨声道同样取最大值，合并为单个 bucket 峰值。
pub fn compute_peaks(wav: &Path, per_second: usize) -> AppResult<Vec<f32>> {
    if per_second == 0 {
        return Err(AppError::Validation("per_second 必须大于 0".into()));
    }
    let mut reader = WavReader::open(wav).map_err(read_error)?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let frames_per_bucket = (spec.sample_rate as usize + per_second - 1) / per_second;

    let samples: Vec<f32> = match spec.sample_format {
        SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(read_error)?,
        SampleFormat::Int => {
            let scale = (1u64 << spec.bits_per_sample.saturating_sub(1).min(31)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / scale))
                .collect::<Result<Vec<_>, _>>()
                .map_err(read_error)?
        }
    };

    let frames = samples.len() / channels;
    let mut peaks = vec![0.0f32; frames.div_ceil(frames_per_bucket)];
    for (frame, chunk) in samples.chunks_exact(channels).enumerate() {
        let peak = chunk.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        let bucket = &mut peaks[frame / frames_per_bucket];
        *bucket = bucket.max(peak);
    }
    Ok(peaks)
}

#[cfg(test)]
mod tests {
    use super::compute_peaks;
    use hound::{SampleFormat, WavSpec, WavWriter};

    /// 生成 1 秒 44.1kHz、幅值 0.5 的单声道 WAV，断言 100 个 bucket 均约为 0.5。
    #[test]
    fn peaks_from_known_wav() {
        let tmp = tempfile::tempdir().unwrap();
        let wav = tmp.path().join("known.wav");
        let spec = WavSpec {
            channels: 1,
            sample_rate: 44_100,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        };
        let mut writer = WavWriter::create(&wav, spec).unwrap();
        for _ in 0..44_100 {
            writer.write_sample(0.5f32).unwrap();
        }
        writer.finalize().unwrap();

        let peaks = compute_peaks(&wav, 100).unwrap();

        assert_eq!(peaks.len(), 100, "1 秒 / 100 points per second");
        for (i, peak) in peaks.iter().enumerate() {
            assert!(
                (peak - 0.5).abs() < 1e-6,
                "bucket {i} 期望 0.5，实际 {peak}"
            );
        }
    }
}
