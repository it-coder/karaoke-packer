use std::fs::File;
use std::path::Path;

use hound::{SampleFormat, WavSpec, WavWriter};
use rubato::{FftFixedInOut, Resampler};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::error::{AppError, AppResult};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioMeta {
    pub duration_ms: u64,
    pub sample_rate: u32,
    pub channels: u16,
}

fn derr(e: impl std::fmt::Display) -> AppError {
    AppError::Validation(format!("decode failed: {e}"))
}

/// 把源声道折叠/复制到 target 个声道（复用 demucs `audio::remix` 语义）。
fn remix_channels(planar: &[Vec<f32>], target: usize) -> Vec<Vec<f32>> {
    let src = planar.len();
    if src == 0 || target == 0 {
        return vec![Vec::new(); target];
    }
    if src == target {
        return planar.to_vec();
    }
    let frames = planar[0].len();
    let mut out = vec![vec![0.0f32; frames]; target];
    for c in 0..target {
        let source = if src == 1 { 0 } else { c.min(src - 1) };
        out[c].copy_from_slice(&planar[source]);
    }
    out
}

/// 把交错排列的样本 `[f0c0, f0c1, ..., f1c0, f1c1, ...]` 拆成平面 `[channel][frame]`。
fn interleave_to_planar(interleaved: &[f32], src_ch: usize) -> Vec<Vec<f32>> {
    let src_ch = src_ch.max(1);
    let mut planar = vec![Vec::with_capacity(interleaved.len() / src_ch); src_ch];
    for chunk in interleaved.chunks_exact(src_ch) {
        for (c, sample) in chunk.iter().enumerate() {
            planar[c].push(*sample);
        }
    }
    planar
}

/// 将任意受 symphonia 支持格式解码、重采样、声道标准化后写成 Float32 WAV。
pub fn decode_to_wav(
    source: &Path,
    out: &Path,
    target_sr: u32,
    target_ch: u16,
) -> AppResult<AudioMeta> {
    let mut hint = Hint::new();
    if let Some(ext) = source.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mss = MediaSourceStream::new(Box::new(File::open(source)?), Default::default());
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(derr)?;
    let mut format = probed.format;

    let track = format.default_track().ok_or_else(|| derr("no default audio track"))?;
    let track_id = track.id;
    let src_sr = track.codec_params.sample_rate.ok_or_else(|| derr("missing sample rate"))?;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(derr)?;

    // 累积解码后的交错样本，再转成平面 [channel][frame]。
    // 注意：部分 MP4/AAC 容器不在 codec_params.channels 中填写声道数（为 None），
    // 必须从实际解码结果的 spec 读取，否则会把双声道交错样本误当作单声道帧，
    // 导致时长翻倍且左右声道混叠。
    let mut interleaved: Vec<f32> = Vec::new();
    let mut decoded_ch: Option<usize> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break
            }
            Err(SymphoniaError::ResetRequired) => continue,
            Err(e) => return Err(derr(e)),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::ResetRequired) => continue,
            Err(e) => return Err(derr(e)),
        };
        let ch = decoded.spec().channels.count().max(1);
        match decoded_ch {
            None => decoded_ch = Some(ch),
            Some(expected) if expected != ch => {
                return Err(derr(format!(
                    "解码声道数不一致: 期望 {expected}, 实际 {ch}"
                )));
            }
            _ => {}
        }
        let mut sbuf = SampleBuffer::<f32>::new(decoded.frames() as u64, decoded.spec().clone());
        sbuf.copy_interleaved_ref(decoded);
        interleaved.extend_from_slice(sbuf.samples());
    }

    let src_ch = decoded_ch.ok_or_else(|| derr("no decoded audio frames"))?;
    let remixed = remix_channels(&interleave_to_planar(&interleaved, src_ch), target_ch as usize);

    let output = if src_sr == target_sr {
        remixed
    } else {
        let total = remixed.first().map_or(0, |c| c.len());
        let mut resampler = FftFixedInOut::<f32>::new(
            src_sr as usize,
            target_sr as usize,
            1024,
            target_ch as usize,
        )
        .map_err(derr)?;
        // FftFixedInOut::new 的 chunk_size 只是期望值，实际输入块会被向上取整为
        // fft_chunks * src_sr / gcd(src_sr, target_sr)。process 只接受这个精确长度，
        // 否则报 "Wrong number of frames ... expected ..."。
        let chunk = resampler.input_frames_next();
        let padded = total.div_ceil(chunk) * chunk;
        let padded_in: Vec<Vec<f32>> = remixed
            .iter()
            .map(|c| {
                let mut v = c.clone();
                v.resize(padded, 0.0);
                v
            })
            .collect();
        let mut result = vec![Vec::new(); target_ch as usize];
        for start in (0..padded).step_by(chunk) {
            let slice: Vec<&[f32]> = padded_in.iter().map(|c| &c[start..start + chunk]).collect();
            let processed = resampler.process(&slice, None).map_err(derr)?;
            for (c, p) in processed.iter().enumerate() {
                result[c].extend_from_slice(p);
            }
        }
        let expected = ((total as u64 * target_sr as u64) + (src_sr as u64 / 2)) / src_sr as u64;
        for c in &mut result {
            c.truncate(expected as usize);
        }
        result
    };

    let out_frames = output.first().map_or(0, |c| c.len());
    let spec = WavSpec {
        channels: target_ch,
        sample_rate: target_sr,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut writer = WavWriter::create(out, spec).map_err(derr)?;
    for f in 0..out_frames {
        for c in 0..target_ch as usize {
            writer.write_sample(output[c][f]).map_err(derr)?;
        }
    }
    writer.finalize().map_err(derr)?;

    let duration_ms = ((out_frames as u64 * 1000) + (target_sr as u64 / 2)) / target_sr as u64;
    Ok(AudioMeta {
        duration_ms,
        sample_rate: target_sr,
        channels: target_ch,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hound::{SampleFormat, WavSpec, WavWriter};
    use std::path::PathBuf;

    fn write_fixture(path: &Path, frames: usize, sr: u32, ch: u16) {
        let spec = WavSpec {
            channels: ch,
            sample_rate: sr,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        };
        let mut writer = WavWriter::create(path, spec).unwrap();
        for n in 0..frames {
            let v = (n % 100) as f32 / 100.0;
            for _ in 0..ch {
                writer.write_sample(v).unwrap();
            }
        }
        writer.finalize().unwrap();
    }

    #[test]
    fn decode_wav_fixture() {
        let tmp = tempfile::tempdir().unwrap();
        let src: PathBuf = tmp.path().join("fixture.wav");
        let out: PathBuf = tmp.path().join("out.wav");
        write_fixture(&src, 44100, 44100, 2);

        let meta = decode_to_wav(&src, &out, 44100, 2).unwrap();

        assert_eq!(meta.sample_rate, 44100);
        assert_eq!(meta.channels, 2);
        assert_eq!(meta.duration_ms, 1000);

        let mut reader = hound::WavReader::open(&out).unwrap();
        let spec = reader.spec();
        assert_eq!(spec.sample_rate, 44100);
        assert_eq!(spec.channels, 2);
        assert_eq!(spec.bits_per_sample, 32);
        assert_eq!(spec.sample_format, SampleFormat::Float);
        let samples: Vec<f32> = reader.samples::<f32>().map(|s| s.unwrap()).collect();
        assert_eq!(samples.len(), 44100 * 2, "交错样本数应为 frames*channels");
    }

    #[test]
    fn decode_resamples_48k_to_44k() {
        let tmp = tempfile::tempdir().unwrap();
        let src: PathBuf = tmp.path().join("fixture48k.wav");
        let out: PathBuf = tmp.path().join("out.wav");
        write_fixture(&src, 48000, 48000, 2);

        let meta = decode_to_wav(&src, &out, 44100, 2).unwrap();

        assert_eq!(meta.sample_rate, 44100);
        assert_eq!(meta.channels, 2);
        // 1s @ 48k 重采样为 1s @ 44.1k，允许四舍五入误差 1ms。
        assert!(
            (meta.duration_ms as i64 - 1000).abs() <= 1,
            "duration_ms={}",
            meta.duration_ms
        );
        let mut reader = hound::WavReader::open(&out).unwrap();
        assert_eq!(reader.spec().sample_rate, 44100);
        let frames = reader.samples::<f32>().count() / 2;
        assert!(
            (frames as i64 - 44100).abs() <= 2,
            "frames={frames}"
        );
    }

    #[test]
    fn interleave_to_planar_keeps_channels_separate() {
        // 3 帧双声道交错样本：左声道恒为 0.1，右声道恒为 0.9。
        let interleaved = [0.1, 0.9, 0.1, 0.9, 0.1, 0.9];
        let planar = interleave_to_planar(&interleaved, 2);
        assert_eq!(planar, vec![vec![0.1, 0.1, 0.1], vec![0.9, 0.9, 0.9]]);

        // 单声道不应把样本误拆成多个通道。
        let mono = interleave_to_planar(&[0.2, 0.4, 0.6], 1);
        assert_eq!(mono, vec![vec![0.2, 0.4, 0.6]]);
    }

    #[test]
    fn decode_rejects_unsupported() {
        let tmp = tempfile::tempdir().unwrap();
        let src: PathBuf = tmp.path().join("fake.mp3");
        let out: PathBuf = tmp.path().join("out.wav");
        std::fs::write(&src, b"this is definitely not a valid audio file").unwrap();

        let result = decode_to_wav(&src, &out, 44100, 2);
        assert!(result.is_err(), "无效音频应返回 Err");
    }
}
