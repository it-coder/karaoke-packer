use std::path::{Path, PathBuf};

use hound::{SampleFormat, WavSpec, WavWriter};
use ndarray::Array2;
use serde::{Deserialize, Serialize};

use demucs_onnx::{audio, Separator, SeparatorOptions};

use crate::error::{AppError, AppResult};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitResultDto {
    pub vocals_path: String,
    pub instrumental_path: String,
    pub duration_ms: u64,
}

pub trait Splitter {
    fn split(&self, wav: &Path, output_dir: &Path) -> AppResult<SplitResultDto>;
}

/// 与 demucs-onnx CLI `--two-stems vocals` 完全一致的伴奏求和：
/// 除 vocal_index 轨外，其余所有轨在 f32 域逐样本相加。
pub fn sum_instrumental(sources: &[Array2<f32>], vocal_index: usize) -> Array2<f32> {
    assert!(!sources.is_empty(), "sources 不能为空");
    let shape = sources[0].raw_dim();
    let mut rest = Array2::<f32>::zeros(shape);
    for (i, source) in sources.iter().enumerate() {
        if i != vocal_index {
            rest = rest + source;
        }
    }
    rest
}

pub fn default_model_path() -> PathBuf {
    if let Ok(p) = std::env::var("DEMUCS_ONNX_MODEL") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    PathBuf::from("/Volumes/san/workspace/todo/karaoke/demucs-onnx/models/htdemucs.onnx")
}

pub struct DemucsSplitter {
    model_path: PathBuf,
}

impl DemucsSplitter {
    pub fn new(model_path: PathBuf) -> Self {
        Self { model_path }
    }

    pub fn with_default_model() -> Self {
        Self::new(default_model_path())
    }
}

fn sderr(e: impl std::fmt::Display) -> AppError {
    AppError::Split(e.to_string())
}

/// 把 [sources][channels][samples] 的扁平 Vec 切成每轨一个 Array2(channels×samples)。
fn to_source_arrays(flat: &[f32], sources: usize, channels: usize, frames: usize) -> Vec<Array2<f32>> {
    let plane = channels * frames;
    let mut out = Vec::with_capacity(sources);
    for s in 0..sources {
        let slice = &flat[s * plane..(s + 1) * plane];
        out.push(Array2::from_shape_vec((channels, frames), slice.to_vec()).expect("shape 匹配"));
    }
    out
}

fn write_stem(path: &Path, data: &Array2<f32>, samplerate: u32) -> AppResult<()> {
    let (channels, frames) = data.dim();
    let spec = WavSpec {
        channels: channels as u16,
        sample_rate: samplerate,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut writer = WavWriter::create(path, spec).map_err(sderr)?;
    for f in 0..frames {
        for c in 0..channels {
            writer.write_sample(data[[c, f]]).map_err(sderr)?;
        }
    }
    writer.finalize().map_err(sderr)?;
    Ok(())
}

impl Splitter for DemucsSplitter {
    fn split(&self, wav: &Path, output_dir: &Path) -> AppResult<SplitResultDto> {
        let mut separator = Separator::new(&self.model_path, SeparatorOptions::default())
            .map_err(sderr)?;
        let cfg = separator.config();
        let sources = cfg.sources.clone();
        let samplerate = cfg.samplerate;
        let channels = cfg.channels;

        let vocal_index = sources
            .iter()
            .position(|s| s == "vocals")
            .ok_or_else(|| AppError::Split("模型缺少 vocals 轨".into()))?;

        let audio = audio::load(wav, samplerate, channels).map_err(sderr)?;
        let frames = audio.frames;
        let flat = separator
            .separate_to_vec(&audio.samples, frames)
            .map_err(sderr)?;

        let arrays = to_source_arrays(&flat, sources.len(), channels, frames);
        let vocals = arrays[vocal_index].clone();
        let instrumental = sum_instrumental(&arrays, vocal_index);

        std::fs::create_dir_all(output_dir)?;
        let vocals_path = output_dir.join("vocals.wav");
        let instrumental_path = output_dir.join("instrumental.wav");
        write_stem(&vocals_path, &vocals, samplerate)?;
        write_stem(&instrumental_path, &instrumental, samplerate)?;

        let duration_ms = ((frames as u64 * 1000) + (samplerate as u64 / 2)) / samplerate as u64;
        Ok(SplitResultDto {
            vocals_path: vocals_path.to_string_lossy().into_owned(),
            instrumental_path: instrumental_path.to_string_lossy().into_owned(),
            duration_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ndarray::arr2;
    use std::path::PathBuf;

    struct FakeSplitter;

    impl Splitter for FakeSplitter {
        fn split(&self, _wav: &Path, output_dir: &Path) -> AppResult<SplitResultDto> {
            Ok(SplitResultDto {
                vocals_path: output_dir.join("vocals.wav").to_string_lossy().into_owned(),
                instrumental_path: output_dir.join("instrumental.wav").to_string_lossy().into_owned(),
                duration_ms: 1000,
            })
        }
    }

    #[test]
    fn mock_splitter_returns_paths() {
        let splitter = FakeSplitter;
        let out = PathBuf::from("/tmp/karaoke/stems");
        let dto = splitter.split(Path::new("/tmp/input.wav"), &out).unwrap();
        assert_eq!(dto.vocals_path, out.join("vocals.wav").to_string_lossy());
        assert_eq!(dto.instrumental_path, out.join("instrumental.wav").to_string_lossy());
        assert_eq!(dto.duration_ms, 1000);
    }

    #[test]
    fn sum_rest_matches_two_stems() {
        // 4 轨 [channels][samples]，vocal_index=2（演示可配置）。
        let s0 = arr2(&[[1.0f32, 2.0], [3.0, 4.0]]);
        let s1 = arr2(&[[10.0f32, 20.0], [30.0, 40.0]]);
        let vocals = arr2(&[[100.0f32, 200.0], [300.0, 400.0]]);
        let s3 = arr2(&[[5.0f32, 6.0], [7.0, 8.0]]);
        let sources = vec![s0.clone(), s1.clone(), vocals.clone(), s3.clone()];

        let rest = sum_instrumental(&sources, 2);

        // CLI 语义：除 vocal_index 外全部 source 逐样本求和。
        assert_eq!(rest, s0 + s1 + s3);
        assert_eq!(rest[[0, 0]], 16.0);
        assert_eq!(rest[[1, 1]], 52.0);
    }
}
