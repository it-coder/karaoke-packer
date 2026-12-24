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
    segment_index: usize,
}

fn push_text_token(
    out: &mut Vec<TranscriptToken>,
    text: &str,
    start_ms: u64,
    end_ms: u64,
    segment_index: usize,
) {
    if text.trim().is_empty() {
        return;
    }
    out.push(TranscriptToken {
        text: text.to_string(),
        start_ms,
        end_ms,
        segment_index,
    });
}

/// 把可能截断 UTF-8 字符的 token 字节流重组为合法字符串 token，并保留 Whisper segment 归属。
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
    let mut buf_segment = 0usize;

    let flush_lossy = |out: &mut Vec<TranscriptToken>,
                       buf: &mut Vec<u8>,
                       start_ms: u64,
                       end_ms: u64,
                       segment_index: usize| {
        if buf.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(buf).into_owned();
        buf.clear();
        push_text_token(out, &text, start_ms, end_ms, segment_index);
    };

    for token in raw {
        if !buf.is_empty() && token.segment_index != buf_segment {
            flush_lossy(&mut out, &mut buf, buf_start_ms, buf_end_ms, buf_segment);
        }
        if token.special || token.bytes.is_empty() {
            flush_lossy(&mut out, &mut buf, buf_start_ms, buf_end_ms, buf_segment);
            continue;
        }
        if buf.is_empty() {
            buf_start_ms = token.start_ms;
            buf_segment = token.segment_index;
        }
        buf.extend_from_slice(&token.bytes);
        buf_end_ms = token.end_ms;

        loop {
            match std::str::from_utf8(&buf) {
                Ok(text) => {
                    push_text_token(&mut out, text, buf_start_ms, buf_end_ms, buf_segment);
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
                    push_text_token(&mut out, text, buf_start_ms, buf_end_ms, buf_segment);
                    buf.drain(..valid);
                }
            }
        }
    }
    flush_lossy(&mut out, &mut buf, buf_start_ms, buf_end_ms, buf_segment);
    out
}

/// 前导静音裁切参数：100ms 窗口 RMS，以全曲 90 分位响度为参考。
const SILENCE_WINDOW_MS: u64 = 100;
const SILENCE_REF_PERCENTILE: f32 = 0.90;
const SILENCE_RELATIVE_THRESHOLD: f32 = 0.05;
const SILENCE_ABSOLUTE_FLOOR: f32 = 0.0015;
/// 需连续 0.8s 超阈值才认定开唱，避开分离残留的偶发尖峰。
const SILENCE_CONFIRM_WINDOWS: usize = 8;
/// 回退 300ms 保留起音，避免裁掉第一个字。
const SILENCE_LEADBACK_MS: u64 = 300;

/// 计算前导静音的裁切起点（采样帧数）；返回 0 表示不裁切。
///
/// demucs 分离出的人声轨在前奏可能仅有极低幅度的伴奏残留，
/// 整段送入 Whisper 会触发 `(音樂)` / `(Music)` 类幻觉歌词。
/// 相对全曲响度做门限，保证均匀低响度录音不会被误裁。
pub fn leading_silence_samples(pcm: &[f32], sample_rate: u32) -> usize {
    if sample_rate == 0 || pcm.is_empty() {
        return 0;
    }
    let window = ((sample_rate as u64 * SILENCE_WINDOW_MS) / 1000).max(1) as usize;
    let n = pcm.len() / window;
    if n < SILENCE_CONFIRM_WINDOWS * 2 {
        return 0;
    }
    let rms: Vec<f32> = pcm[..n * window]
        .chunks_exact(window)
        .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / window as f32).sqrt())
        .collect();
    let mut sorted = rms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let reference = sorted[(sorted.len() as f32 * SILENCE_REF_PERCENTILE) as usize];
    let threshold = (reference * SILENCE_RELATIVE_THRESHOLD).max(SILENCE_ABSOLUTE_FLOOR);

    let first_active = rms
        .windows(SILENCE_CONFIRM_WINDOWS)
        .position(|w| w.iter().all(|v| *v > threshold));
    match first_active {
        Some(idx) => {
            let leadback = ((sample_rate as u64 * SILENCE_LEADBACK_MS) / 1000) as usize;
            (idx * window).saturating_sub(leadback)
        }
        None => 0,
    }
}

const MUSIC_ANNOTATION_KEYWORDS: &[&str] = &[
    "音乐", "音樂", "music", "instrumental", "伴奏", "纯音乐", "純音樂", "bgm",
];
const OPEN_BRACKETS: &[&str] = &["(", "（", "[", "【", "〔"];
const CLOSE_BRACKETS: &[&str] = &[")", "）", "]", "】", "〕"];

fn is_music_annotation_keyword(text: &str) -> bool {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let lower = compact.to_lowercase();
    MUSIC_ANNOTATION_KEYWORDS
        .iter()
        .any(|keyword| lower.contains(keyword))
}

/// 过滤 Whisper 在静音/纯音乐窗口生成的「(音乐)」「[Music]」类标注幻觉。
///
/// 只丢弃左括号起始、片段内含音乐标注关键词的连续 token 序列（最多 10 个），
/// 以及紧跟其后、因跨 segment 而落单的右括号；普通歌词不受影响。
pub fn filter_music_annotation_tokens(tokens: Vec<TranscriptToken>) -> Vec<TranscriptToken> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    let mut drop_trailing_close = false;
    while i < tokens.len() {
        let text = tokens[i].text.trim();
        if drop_trailing_close && CLOSE_BRACKETS.contains(&text) {
            drop_trailing_close = false;
            i += 1;
            continue;
        }
        drop_trailing_close = false;
        if OPEN_BRACKETS.contains(&text) {
            let mut j = i + 1;
            let mut inner_text = String::new();
            let mut end = None;
            while j < tokens.len() && j <= i + 10 {
                let inner = tokens[j].text.trim();
                if CLOSE_BRACKETS.contains(&inner) {
                    end = Some(j);
                    break;
                }
                if OPEN_BRACKETS.contains(&inner) && j > i + 1 {
                    break;
                }
                inner_text.push_str(inner);
                j += 1;
            }
            if is_music_annotation_keyword(&inner_text) {
                // 若标注未在本段闭合，下一个 token 若是右括号则一并丢弃。
                drop_trailing_close = end.is_none();
                i = end.map_or(j, |e| e + 1);
                continue;
            }
        }
        out.push(tokens[i].clone());
        i += 1;
    }
    out
}

/// 退化判定：单字均长 > 1.5s 且时长高度一致（变异系数 < 0.35），
/// 说明 Whisper 把 30s 窗口按 token 数线性均分，而非真实发音时间。
const DEGENERATE_MIN_MEAN_MS: f64 = 1_500.0;
const DEGENERATE_MAX_CV: f64 = 0.35;

pub fn is_degenerate_timing(tokens: &[TranscriptToken]) -> bool {
    if tokens.len() < 3 {
        return false;
    }
    let durations: Vec<f64> = tokens
        .iter()
        .map(|t| t.end_ms.saturating_sub(t.start_ms) as f64)
        .collect();
    let mean = durations.iter().sum::<f64>() / durations.len() as f64;
    if mean < DEGENERATE_MIN_MEAN_MS {
        return false;
    }
    let variance = durations
        .iter()
        .map(|d| (d - mean).powi(2))
        .sum::<f64>()
        / durations.len() as f64;
    variance.sqrt() / mean < DEGENERATE_MAX_CV
}

const ENERGY_BUCKET_MS: u64 = 10;
const ENERGY_SMOOTH_BUCKETS: usize = 5;
const ENERGY_ISLAND_THRESHOLD_RATIO: f32 = 0.15;
const ENERGY_MIN_ISLAND_MS: u64 = 80;
const ENERGY_MIN_GAP_MS: u64 = 50;

/// 用 16kHz 单声道 PCM 的短时能量为退化段重新分配词级时间。
///
/// 提取连续高能量「发声岛」；岛数与词数一致时直接对齐，否则退化为累计能量等分。
/// 与 `peaks.rs` 同源的稀疏能量思路，但仅在检测到退化时调用，正常时间戳不动。
pub fn redistribute_by_energy(tokens: &mut [TranscriptToken], pcm: &[f32], sample_rate: u32) {
    if tokens.len() < 2 || sample_rate == 0 || pcm.is_empty() {
        return;
    }
    let window_start_ms = tokens[0].start_ms;
    let window_end_ms = tokens
        .last()
        .expect("tokens 非空")
        .end_ms
        .max(window_start_ms + 1);
    let bucket_frames = ((sample_rate as u64 * ENERGY_BUCKET_MS) / 1000).max(1) as usize;
    let start_frame = ((window_start_ms as u64 * sample_rate as u64) / 1000) as usize;
    let end_frame = ((window_end_ms as u64 * sample_rate as u64) / 1000) as usize;
    if start_frame >= pcm.len() {
        return;
    }
    let end_frame = end_frame.min(pcm.len());
    let slice = &pcm[start_frame..end_frame];
    let n_buckets = slice.len() / bucket_frames;
    if n_buckets < tokens.len() * 2 {
        return;
    }
    let rms: Vec<f32> = slice[..n_buckets * bucket_frames]
        .chunks_exact(bucket_frames)
        .map(|c| (c.iter().map(|v| v * v).sum::<f32>() / bucket_frames as f32).sqrt())
        .collect();
    let half = ENERGY_SMOOTH_BUCKETS / 2;
    let smooth: Vec<f32> = (0..n_buckets)
        .map(|i| {
            let lo = i.saturating_sub(half);
            let hi = (i + half + 1).min(n_buckets);
            rms[lo..hi].iter().sum::<f32>() / (hi - lo) as f32
        })
        .collect();
    let max_rms = smooth.iter().copied().fold(0.0f32, f32::max);
    if max_rms <= 0.0 {
        return;
    }
    let threshold = max_rms * ENERGY_ISLAND_THRESHOLD_RATIO;

    // 提取连续高能量岛，间隔过短的合并。
    let mut islands: Vec<(u64, u64)> = Vec::new();
    let mut i = 0;
    while i < n_buckets {
        if smooth[i] > threshold {
            let start = i;
            while i < n_buckets && smooth[i] > threshold {
                i += 1;
            }
            let s_ms = window_start_ms + start as u64 * ENERGY_BUCKET_MS;
            let e_ms = window_start_ms + i as u64 * ENERGY_BUCKET_MS;
            if e_ms.saturating_sub(s_ms) >= ENERGY_MIN_ISLAND_MS {
                if let Some(last) = islands.last_mut() {
                    if s_ms.saturating_sub(last.1) < ENERGY_MIN_GAP_MS {
                        last.1 = e_ms;
                        continue;
                    }
                }
                islands.push((s_ms, e_ms));
            }
        } else {
            i += 1;
        }
    }
    if islands.len() == tokens.len() {
        for (token, (s, e)) in tokens.iter_mut().zip(islands) {
            token.start_ms = s;
            token.end_ms = e;
        }
        return;
    }

    // 岛数与词数不一致：按累计能量等分，保证单调、不越界。
    let total: f32 = smooth.iter().sum();
    if total <= 0.0 {
        return;
    }
    let mut cum = 0.0f32;
    let mut boundaries = Vec::with_capacity(tokens.len() + 1);
    boundaries.push(window_start_ms);
    let mut next_bucket = 0;
    for k in 1..tokens.len() {
        let target = total * k as f32 / tokens.len() as f32;
        while next_bucket < n_buckets && cum < target {
            cum += smooth[next_bucket];
            next_bucket += 1;
        }
        let ms = window_start_ms + next_bucket as u64 * ENERGY_BUCKET_MS;
        let prev = *boundaries.last().expect("boundaries 非空");
        let mut clamped = ms.max(prev + ENERGY_MIN_ISLAND_MS);
        if k < tokens.len() {
            let latest = window_end_ms
                .saturating_sub((tokens.len() - k) as u64 * ENERGY_MIN_ISLAND_MS);
            clamped = clamped.min(latest.max(prev + 1));
        }
        boundaries.push(clamped);
    }
    boundaries.push(window_end_ms);
    for (idx, token) in tokens.iter_mut().enumerate() {
        token.start_ms = boundaries[idx];
        token.end_ms = boundaries[idx + 1].max(token.start_ms + 1);
    }
}

/// segment 无语音概率超过该阈值时整段丢弃（对齐 whisper-timestamped 默认 0.6）。
const NO_SPEECH_THRESHOLD: f32 = 0.60;

impl Transcriber for WhisperTranscriber {
    fn transcribe(&self, wav: &Path, model: &Path) -> AppResult<Vec<TranscriptToken>> {
        let pcm = read_wav_16k_mono(wav)?;
        let leading = leading_silence_samples(&pcm, 16_000);
        let offset_ms = ((leading as u64 * 1000) + 8_000) / 16_000;
        let whisper_pcm = &pcm[leading..];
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
        params.set_split_on_word(true);
        params.set_max_len(32);
        params.set_temperature(0.2);
        params.set_entropy_thold(2.4);
        params.set_logprob_thold(-1.0);
        params.set_no_speech_thold(NO_SPEECH_THRESHOLD);
        // 提示输出带标点的简体中文歌词，与 karaoke-gen 促标点策略一致。
        params.set_initial_prompt("以下是简体中文流行歌曲歌词，请按句输出并保留逗号和句号。");
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        state
            .full(params, whisper_pcm)
            .map_err(|e| AppError::Transcribe(format!("Whisper 推理失败: {e}")))?;

        // 一次取回每个 token 的原始字节与时间戳，再按字节流重组，
        // 避免逐 token 强制 UTF-8 校验在中文上失败。
        let eot = ctx.token_eot();
        let mut raw = Vec::new();
        for segment in state.as_iter() {
            if segment.no_speech_probability() > NO_SPEECH_THRESHOLD {
                continue;
            }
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
                // whisper.cpp 的 t0/t1 以 10ms（百分之一秒）为单位，×10 转为毫秒，
                // 再把前导静音裁切掉的时长补回，保证与原始音频对齐。
                raw.push(RawTokenBytes {
                    bytes,
                    start_ms: (data.t0.max(0) as u64) * 10 + offset_ms,
                    end_ms: (data.t1.max(0) as u64) * 10 + offset_ms,
                    special: token.token_id() >= eot,
                    segment_index: segment.segment_index().max(0) as usize,
                });
            }
        }
        let mut tokens = filter_music_annotation_tokens(merge_token_bytes(raw));
        // 仅对时间戳退化的 Whisper segment 用人声能量重分配词时间。
        let mut i = 0;
        while i < tokens.len() {
            let segment = tokens[i].segment_index;
            let mut j = i + 1;
            while j < tokens.len() && tokens[j].segment_index == segment {
                j += 1;
            }
            if is_degenerate_timing(&tokens[i..j]) {
                redistribute_by_energy(&mut tokens[i..j], &pcm, 16_000);
            }
            i = j;
        }
        Ok(tokens)
    }
}

#[cfg(test)]
mod merge_token_tests {
    use super::*;

    fn raw(bytes: &[u8], start_ms: u64, end_ms: u64) -> RawTokenBytes {
        raw_in_segment(bytes, start_ms, end_ms, 0)
    }

    fn raw_in_segment(bytes: &[u8], start_ms: u64, end_ms: u64, segment_index: usize) -> RawTokenBytes {
        RawTokenBytes {
            bytes: bytes.to_vec(),
            start_ms,
            end_ms,
            special: false,
            segment_index,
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
                segment_index: 0,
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
                    segment_index: 0,
                },
                TranscriptToken {
                    text: "好".into(),
                    start_ms: 0,
                    end_ms: 400,
                    segment_index: 0,
                },
            ]
        );
    }

    #[test]
    fn preserves_segment_boundaries_through_merge() {
        let tokens = vec![
            raw_in_segment("你".as_bytes(), 0, 200, 0),
            raw_in_segment("好".as_bytes(), 200, 400, 0),
            raw_in_segment("世".as_bytes(), 400, 600, 1),
            raw_in_segment("界".as_bytes(), 600, 800, 1),
        ];

        let merged = merge_token_bytes(tokens);

        assert_eq!(
            merged.iter().map(|t| (t.text.as_str(), t.segment_index)).collect::<Vec<_>>(),
            vec![("你", 0), ("好", 0), ("世", 1), ("界", 1)]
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
mod intro_silence_tests {
    use super::*;

    fn pcm_with_silence(silence_secs: usize, speech_secs: usize, sr: u32) -> Vec<f32> {
        let mut pcm = vec![0.001f32; silence_secs * sr as usize];
        for i in 0..speech_secs * sr as usize {
            // 用低频调制模拟人声幅度起伏，避免恒幅信号。
            pcm.push(0.25 * ((i as f32 * 0.01).sin() * 0.5 + 0.5));
        }
        pcm
    }

    #[test]
    fn leading_silence_samples_skips_intro_silence() {
        let pcm = pcm_with_silence(7, 3, 16_000);

        let start = leading_silence_samples(&pcm, 16_000);

        assert!(
            (102_400..=112_000).contains(&start),
            "应跳过前 7s 静音并略回退以保留起音，实际起点 {} 帧 ({:.2}s)",
            start,
            start as f32 / 16_000.0
        );
    }

    #[test]
    fn leading_silence_samples_does_not_cut_normal_audio() {
        let pcm = vec![0.3f32; 3 * 16_000];

        assert_eq!(leading_silence_samples(&pcm, 16_000), 0);
    }

    #[test]
    fn leading_silence_samples_keeps_uniformly_quiet_speech() {
        // 全曲均匀低响度时没有「前导静音」，不能把整首歌裁掉。
        let pcm = vec![0.005f32; 3 * 16_000];

        assert_eq!(leading_silence_samples(&pcm, 16_000), 0);
    }

    #[test]
    fn filter_music_annotation_tokens_drops_intro_music_label() {
        let tokens = vec![
            TranscriptToken::new("(", 30, 3_730),
            TranscriptToken::new("音", 3_730, 14_920),
            TranscriptToken::new("樂", 14_920, 26_100),
            TranscriptToken::new(")", 26_860, 29_840),
            TranscriptToken::new("從", 29_870, 30_560),
            TranscriptToken::new("靠", 30_560, 31_280),
        ];

        let filtered = filter_music_annotation_tokens(tokens);

        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[0].text, "從");
        assert_eq!(filtered[0].start_ms, 29_870);
        assert_eq!(filtered[1].text, "靠");
    }

    #[test]
    fn filter_music_annotation_tokens_keeps_plain_lyrics() {
        let tokens = vec![
            TranscriptToken::new("青", 100, 300),
            TranscriptToken::new("藏", 300, 500),
        ];

        let filtered = filter_music_annotation_tokens(tokens.clone());

        assert_eq!(filtered, tokens);
    }
}

#[cfg(test)]
mod degenerate_timing_tests {
    use super::*;

    #[test]
    fn detects_uniform_window_timestamps_but_not_normal_speech() {
        let degenerate = vec![
            TranscriptToken::new("青", 0, 10_000),
            TranscriptToken::new("藏", 10_000, 20_000),
            TranscriptToken::new("高", 20_000, 30_000),
        ];
        let normal = vec![
            TranscriptToken::new("青", 100, 320),
            TranscriptToken::new("藏", 350, 610),
            TranscriptToken::new("高", 650, 900),
        ];

        assert!(is_degenerate_timing(&degenerate));
        assert!(!is_degenerate_timing(&normal));
    }

    #[test]
    fn redistribute_by_energy_snaps_words_to_speech_bursts() {
        // 6s PCM：0-2s 静音、2-3s 发声、3-4s 静音、4-5s 发声、5-6s 静音。
        let sr = 16_000u32;
        let mut pcm = vec![0.0005f32; 6 * sr as usize];
        for i in (2 * sr as usize..3 * sr as usize).chain(4 * sr as usize..5 * sr as usize) {
            pcm[i] = 0.4 * ((i as f32 * 0.02).sin() * 0.4 + 0.6);
        }
        let mut tokens = vec![
            TranscriptToken::new("青", 0, 3_000),
            TranscriptToken::new("藏", 3_000, 6_000),
        ];

        redistribute_by_energy(&mut tokens, &pcm, sr);

        assert!(
            (1_900..=2_200).contains(&tokens[0].start_ms)
                && (2_800..=3_100).contains(&tokens[0].end_ms),
            "首词应对齐第一个发声岛，实际 {:?}",
            tokens[0]
        );
        assert!(
            (3_900..=4_200).contains(&tokens[1].start_ms)
                && (4_800..=5_100).contains(&tokens[1].end_ms),
            "次词应对齐第二个发声岛，实际 {:?}",
            tokens[1]
        );
        assert!(tokens[0].end_ms <= tokens[1].start_ms, "重分配后应保持单调");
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
                TranscriptToken::new("你好", 100, 400),
                TranscriptToken::new("，", 400, 450),
                TranscriptToken::new("世界", 500, 900),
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
