use std::fs;
use std::path::{Path, PathBuf};

use rubato::{FftFixedInOut, Resampler};

use crate::error::{AppError, AppResult};
use crate::pipeline::lyrics::TranscriptToken;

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

/// 转写器抽象：便于用 FakeTranscriber 做纯逻辑闭环测试。
pub trait Transcriber {
    fn transcribe(&self, wav: &Path, model: &Path) -> AppResult<Vec<TranscriptToken>>;
}

/// 基于 whisper.cpp（whisper-rs 绑定）的本地转写器。
pub struct WhisperTranscriber;

impl Default for WhisperTranscriber {
    fn default() -> Self {
        Self
    }
}

fn wav_err(e: hound::Error) -> AppError {
    AppError::Transcribe(format!("读取 WAV 失败: {e}"))
}

/// 读取 WAV → 16kHz 单声道 f32 PCM（whisper.cpp 固定要求 16k/mono）。
fn read_wav_16k_mono(wav: &Path) -> AppResult<Vec<f32>> {
    let mut reader = hound::WavReader::open(wav).map_err(wav_err)?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(wav_err)?,
        hound::SampleFormat::Int => {
            let scale = (1i64 << spec.bits_per_sample.saturating_sub(1)) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / scale))
                .collect::<Result<Vec<_>, _>>()
                .map_err(wav_err)?
        }
    };

    let frames = raw.len() / channels;
    let mut mono = vec![0.0f32; frames];
    for (i, sample) in raw.iter().enumerate() {
        mono[i / channels] += *sample / channels as f32;
    }

    if spec.sample_rate == 16_000 {
        return Ok(mono);
    }

    // FftFixedInOut 的 chunk_size 只是期望值，实际输入块会向上取整为
    // fft_chunks * sr / gcd(sr, 16000)（如 44.1k→16k 为 3087），必须按
    // input_frames_next() 切块，否则 process 报 "Wrong number of frames"。
    let orig_len = mono.len();
    let mut resampler = FftFixedInOut::<f32>::new(spec.sample_rate as usize, 16_000, 1024, 1)
        .map_err(|e| AppError::Transcribe(format!("重采样初始化失败: {e}")))?;
    let chunk = resampler.input_frames_next();
    let padded_len = orig_len.div_ceil(chunk) * chunk;
    mono.resize(padded_len, 0.0);
    let mut out = Vec::new();
    for start in (0..padded_len).step_by(chunk) {
        let processed = resampler
            .process(&[&mono[start..start + chunk]], None)
            .map_err(|e| {
                AppError::Transcribe(format!(
                    "重采样失败 (sr={} -> 16000, chunk={chunk}): {e}",
                    spec.sample_rate
                ))
            })?;
        out.extend_from_slice(&processed[0]);
    }
    // 以原始（未补齐）长度换算目标帧数，避免把补齐静音当成音频尾巴。
    let expected = ((orig_len as u64 * 16_000) + (spec.sample_rate as u64 / 2))
        / spec.sample_rate as u64;
    out.truncate(expected as usize);
    Ok(out)
}

/// 单个 Whisper token 的原始字节与时间戳。
///
/// Whisper 对中文等语言会把一个 UTF-8 字符拆到相邻多个 token（例如 3 字节汉字
/// 拆成 1+1+1），因此不能逐 token 做 UTF-8 校验，必须按字节流重组。
#[derive(Clone, Debug, PartialEq, Eq)]
struct RawTokenBytes {
    bytes: Vec<u8>,
    start_ms: u64,
    end_ms: u64,
    special: bool,
}

fn push_text_token(out: &mut Vec<TranscriptToken>, text: &str, start_ms: u64, end_ms: u64) {
    if text.trim().is_empty() {
        return;
    }
    out.push(TranscriptToken {
        text: text.to_string(),
        start_ms,
        end_ms,
    });
}

/// 把可能截断 UTF-8 字符的 token 字节流重组为合法字符串 token。
///
/// - 完整字符的字节凑齐后立即产出；字符跨多个 token 时，时间跨度取首字节 token
///   的起点到末字节 token 的终点。
/// - 特殊 token 不产出文本；此前若挂起不完整字节，按宽松解码收尾，避免污染后续。
/// - 空白 token 忽略，与旧实现保持一致的过滤语义。
fn merge_token_bytes(raw: impl IntoIterator<Item = RawTokenBytes>) -> Vec<TranscriptToken> {
    let mut out = Vec::new();
    let mut buf: Vec<u8> = Vec::new();
    let mut buf_start_ms = 0u64;
    let mut buf_end_ms = 0u64;

    let flush_lossy = |out: &mut Vec<TranscriptToken>,
                       buf: &mut Vec<u8>,
                       start_ms: u64,
                       end_ms: u64| {
        if buf.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(buf).into_owned();
        buf.clear();
        push_text_token(out, &text, start_ms, end_ms);
    };

    for token in raw {
        if token.special || token.bytes.is_empty() {
            flush_lossy(&mut out, &mut buf, buf_start_ms, buf_end_ms);
            continue;
        }
        if buf.is_empty() {
            buf_start_ms = token.start_ms;
        }
        buf.extend_from_slice(&token.bytes);
        buf_end_ms = token.end_ms;

        loop {
            match std::str::from_utf8(&buf) {
                Ok(text) => {
                    push_text_token(&mut out, text, buf_start_ms, buf_end_ms);
                    buf.clear();
                    break;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    if valid == 0 {
                        // 开头就是被截断的多字节字符，继续积累后续 token。
                        break;
                    }
                    let text = std::str::from_utf8(&buf[..valid])
                        .expect("valid_up_to 前缀必为合法 UTF-8");
                    push_text_token(&mut out, text, buf_start_ms, buf_end_ms);
                    buf.drain(..valid);
                }
            }
        }
    }
    flush_lossy(&mut out, &mut buf, buf_start_ms, buf_end_ms);
    out
}

impl Transcriber for WhisperTranscriber {
    fn transcribe(&self, wav: &Path, model: &Path) -> AppResult<Vec<TranscriptToken>> {
        let pcm = read_wav_16k_mono(wav)?;
        let ctx = whisper_rs::WhisperContext::new_with_params(
            model,
            whisper_rs::WhisperContextParameters::default(),
        )
        .map_err(|e| AppError::Transcribe(format!("加载 Whisper 模型失败: {e}")))?;
        let mut state = ctx
            .create_state()
            .map_err(|e| AppError::Transcribe(format!("创建 Whisper state 失败: {e}")))?;

        let mut params =
            whisper_rs::FullParams::new(whisper_rs::SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some("zh"));
        // whisper.cpp 的 token-level timestamps 即 Python 侧的 word_timestamps。
        params.set_token_timestamps(true);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        state
            .full(params, &pcm)
            .map_err(|e| AppError::Transcribe(format!("Whisper 推理失败: {e}")))?;

        // 一次取回每个 token 的原始字节与时间戳，再按字节流重组，
        // 避免逐 token 强制 UTF-8 校验在中文上失败。
        let eot = ctx.token_eot();
        let mut raw = Vec::new();
        for segment in state.as_iter() {
            for idx in 0..segment.n_tokens() {
                let token = segment.get_token(idx).ok_or_else(|| {
                    AppError::Transcribe(format!(
                        "读取 token 失败: segment {} token {idx}",
                        segment.segment_index()
                    ))
                })?;
                let bytes = token
                    .to_bytes()
                    .map_err(|e| AppError::Transcribe(format!("读取 token 字节失败: {e}")))?
                    .to_vec();
                let data = token.token_data();
                // whisper.cpp 的 t0/t1 以 10ms（百分之一秒）为单位，×10 转为毫秒。
                raw.push(RawTokenBytes {
                    bytes,
                    start_ms: (data.t0.max(0) as u64) * 10,
                    end_ms: (data.t1.max(0) as u64) * 10,
                    special: token.token_id() >= eot,
                });
            }
        }
        Ok(merge_token_bytes(raw))
    }
}

#[cfg(test)]
mod merge_token_tests {
    use super::*;

    fn raw(bytes: &[u8], start_ms: u64, end_ms: u64) -> RawTokenBytes {
        RawTokenBytes {
            bytes: bytes.to_vec(),
            start_ms,
            end_ms,
            special: false,
        }
    }

    #[test]
    fn reassembles_chinese_char_split_across_tokens() {
        // "你" = E4 BD A0，被 Whisper 拆成三个单字节 token。
        let tokens = vec![
            raw(&[0xE4], 100, 200),
            raw(&[0xBD], 200, 300),
            raw(&[0xA0], 300, 450),
        ];

        let merged = merge_token_bytes(tokens);

        assert_eq!(
            merged,
            vec![TranscriptToken {
                text: "你".into(),
                start_ms: 100,
                end_ms: 450,
            }]
        );
    }

    #[test]
    fn splits_valid_prefix_and_keeps_partial_tail() {
        // token0 = "你" + "好" 的前两字节 E5 A5；token1 = "好" 的末字节 BD。
        let tokens = vec![
            raw(&[0xE4, 0xBD, 0xA0, 0xE5, 0xA5], 0, 200),
            raw(&[0xBD], 200, 400),
        ];

        let merged = merge_token_bytes(tokens);

        assert_eq!(
            merged,
            vec![
                TranscriptToken {
                    text: "你".into(),
                    start_ms: 0,
                    end_ms: 200,
                },
                TranscriptToken {
                    text: "好".into(),
                    start_ms: 0,
                    end_ms: 400,
                },
            ]
        );
    }

    #[test]
    fn skips_special_and_whitespace_tokens_and_flushes_stray_bytes() {
        let mut special = raw(b"<|endoftext|>", 0, 50);
        special.special = true;
        let tokens = vec![
            raw(b" ", 0, 50),
            raw(&[0xE4, 0xBD], 50, 100), // 不完整且后面被特殊 token 打断
            special,
            raw("a".as_bytes(), 500, 600),
        ];

        let merged = merge_token_bytes(tokens);

        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].text, "\u{FFFD}");
        assert_eq!((merged[0].start_ms, merged[0].end_ms), (50, 100));
        assert_eq!(merged[1].text, "a");
        assert_eq!((merged[1].start_ms, merged[1].end_ms), (500, 600));
    }
}

#[cfg(test)]
mod resample_tests {
    use super::*;
    use hound::{SampleFormat, WavSpec, WavWriter};

    fn write_wav(path: &Path, frames: usize, sr: u32) {
        let spec = WavSpec {
            channels: 2,
            sample_rate: sr,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        };
        let mut writer = WavWriter::create(path, spec).unwrap();
        for n in 0..frames {
            let v = ((n % 200) as f32 / 200.0 - 0.5) * 0.5;
            writer.write_sample(v).unwrap();
            writer.write_sample(v).unwrap();
        }
        writer.finalize().unwrap();
    }

    #[test]
    fn read_wav_16k_mono_resamples_44k_and_48k() {
        let tmp = tempfile::tempdir().unwrap();
        for (sr, frames) in [(44_100u32, 44_100usize), (48_000, 48_000)] {
            let path = tmp.path().join(format!("in_{sr}.wav"));
            write_wav(&path, frames, sr);

            let pcm = read_wav_16k_mono(&path).unwrap();

            let expected = frames * 16_000 / sr as usize;
            assert_eq!(
                pcm.len(),
                expected,
                "sr={sr} 应精确产出 1 秒 16k 单声道（不含补齐静音）"
            );
            assert!(pcm.iter().all(|v| v.abs() <= 1.0), "样本应在 [-1,1]");
            let energy: f32 = pcm.iter().map(|v| v * v).sum();
            assert!(energy > 1.0, "sr={sr} 重采样结果不应接近静音");
        }
    }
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

#[cfg(test)]
mod fake_transcriber_tests {
    use super::*;
    use crate::pipeline::lyrics::tokens_to_timeline;

    struct FakeTranscriber {
        tokens: Vec<TranscriptToken>,
    }

    impl Transcriber for FakeTranscriber {
        fn transcribe(&self, _wav: &Path, _model: &Path) -> AppResult<Vec<TranscriptToken>> {
            Ok(self.tokens.clone())
        }
    }

    #[test]
    fn fake_transcriber_tokens_are_normalized() {
        let fake = FakeTranscriber {
            tokens: vec![
                TranscriptToken {
                    text: "你好".into(),
                    start_ms: 100,
                    end_ms: 400,
                },
                TranscriptToken {
                    text: "，".into(),
                    start_ms: 400,
                    end_ms: 450,
                },
                TranscriptToken {
                    text: "世界".into(),
                    start_ms: 500,
                    end_ms: 900,
                },
            ],
        };

        let tokens = fake
            .transcribe(Path::new("vocals.wav"), Path::new("model.bin"))
            .unwrap();
        let timeline = tokens_to_timeline(tokens, 60_000);

        assert_eq!(timeline.lines.len(), 2, "FakeTranscriber 输出应被断为两行");
        assert_eq!(timeline.lines[0].text, "你好，");
        assert_eq!(timeline.lines[1].text, "世界");
        assert_eq!(timeline.lines[0].words.len(), 2);
        assert!(
            timeline
                .lines
                .iter()
                .all(|l| l.words.iter().all(|w| !w.reviewed)),
            "初稿词应全部待校对"
        );
    }
}
