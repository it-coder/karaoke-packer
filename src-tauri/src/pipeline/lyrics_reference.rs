use std::path::Path;

use crate::domain::timeline::{LyricLine, LyricWord, Timeline};
use crate::error::{AppError, AppResult};

use super::zh_map::to_simplified;

const MATCH_SCORE: i32 = 3;
const SUBSTITUTE_SCORE: i32 = -2;
const GAP_SCORE: i32 = -3;
/// 低于该精确匹配率时认为参考歌词与音频不匹配，保留原时间轴。
const MIN_MATCH_RATIO: f32 = 0.40;
const MAX_ALIGN_CHARS: usize = 2_000;

fn is_ideograph(c: char) -> bool {
    ('\u{3400}'..='\u{9FFF}').contains(&c)
        || ('\u{F900}'..='\u{FAFF}').contains(&c)
        || ('\u{20000}'..='\u{2A6DF}').contains(&c)
        || ('\u{3005}'..='\u{3007}').contains(&c)
        || ('\u{3040}'..='\u{30FF}').contains(&c)
        || ('\u{AC00}'..='\u{D7AF}').contains(&c)
}

/// 归一化用于对齐的字符：繁→简、全角→半角、拉丁小写，忽略标点与空白。
fn normalize_char(c: char) -> Option<char> {
    let c = to_simplified(c);
    let code = c as u32;
    let c = if (0xFF01..=0xFF5E).contains(&code) {
        char::from_u32(code - 0xFEE0).unwrap_or(c)
    } else {
        c
    };
    if c.is_whitespace() || c.is_control() {
        return None;
    }
    if c.is_ascii_alphanumeric() || is_ideograph(c) {
        Some(c.to_ascii_lowercase())
    } else {
        None
    }
}

fn is_metadata_line(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return true;
    }
    const LABELS: &[&str] = &[
        "词:", "詞:", "曲:", "编曲", "編曲", "监制", "監製", "制作", "製作",
        "出品", "发行", "發行", "演唱", "歌手", "专辑", "專輯", "未经著作权",
        "未經著作權", "版权", "版權", "lyrics", "composer", "producer",
    ];
    let lower = t.to_lowercase();
    if LABELS.iter().any(|label| lower.starts_with(label)) || lower.contains("著作权") || lower.contains("著作權") {
        return true;
    }
    // 「退出 - 夏婉安」类标题/歌手行
    if t.len() <= 40 && (t.contains(" - ") || t.contains(" -")) && !t.contains('，') && !t.contains(',') {
        return true;
    }
    false
}

/// 解析参考歌词文本：忽略元数据行、版权声明与空行。
pub fn parse_reference_lyrics(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !is_metadata_line(line))
        .map(str::to_string)
        .collect()
}

#[derive(Clone, Copy)]
struct TimedChar {
    ch: char,
    start_ms: u64,
    end_ms: u64,
}

/// 展开 Whisper 时间轴中的词为归一化字符流，按字符等分分配词内时间。
fn flatten_timeline(timeline: &Timeline) -> Vec<TimedChar> {
    let mut out = Vec::new();
    for line in &timeline.lines {
        for word in &line.words {
            let chars: Vec<char> = word.text.chars().collect();
            let valid: Vec<(usize, char)> = chars
                .iter()
                .enumerate()
                .filter_map(|(idx, c)| normalize_char(*c).map(|nc| (idx, nc)))
                .collect();
            if valid.is_empty() {
                continue;
            }
            let n = chars.len() as u64;
            let span = word.end_ms.saturating_sub(word.start_ms);
            for (idx, nc) in valid {
                let start = word.start_ms.saturating_add(span * idx as u64 / n);
                let end = word
                    .start_ms
                    .saturating_add(span * (idx as u64 + 1) / n)
                    .max(start + 1);
                out.push(TimedChar {
                    ch: nc,
                    start_ms: start,
                    end_ms: end,
                });
            }
        }
    }
    out
}

/// 构造参考歌词的归一化字符流与每行区间。
fn flatten_reference(lines: &[String]) -> (Vec<char>, Vec<(usize, usize)>) {
    let mut chars = Vec::new();
    let mut ranges = Vec::with_capacity(lines.len());
    for line in lines {
        let lo = chars.len();
        for c in line.chars().filter_map(normalize_char) {
            chars.push(c);
        }
        ranges.push((lo, chars.len()));
    }
    (chars, ranges)
}

/// 全局序列对齐（Needleman-Wunsch 简化版）：返回每个参考字符对应的 Whisper 字符索引。
fn align_chars(reference: &[char], whisper: &[TimedChar]) -> Vec<Option<usize>> {
    let n = reference.len();
    let m = whisper.len();
    let stride = m + 1;
    let mut score = vec![0i32; (n + 1) * stride];
    let mut trace = vec![0u8; (n + 1) * stride]; // 0=diag, 1=up(ref gap), 2=left(whisper gap)
    for i in 1..=n {
        score[i * stride] = score[(i - 1) * stride] + GAP_SCORE;
        trace[i * stride] = 1;
    }
    for j in 1..=m {
        score[j] = score[j - 1] + GAP_SCORE;
        trace[j] = 2;
    }
    for i in 1..=n {
        for j in 1..=m {
            let diag = score[(i - 1) * stride + j - 1]
                + if reference[i - 1] == whisper[j - 1].ch {
                    MATCH_SCORE
                } else {
                    SUBSTITUTE_SCORE
                };
            let up = score[(i - 1) * stride + j] + GAP_SCORE;
            let left = score[i * stride + j - 1] + GAP_SCORE;
            let mut best = diag;
            let mut dir = 0u8;
            if up > best {
                best = up;
                dir = 1;
            }
            if left > best {
                best = left;
                dir = 2;
            }
            score[i * stride + j] = best;
            trace[i * stride + j] = dir;
        }
    }
    let mut aligned = vec![None; n];
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        match trace[i * stride + j] {
            0 => {
                aligned[i - 1] = Some(j - 1);
                i -= 1;
                j -= 1;
            }
            1 => i -= 1,
            _ => j -= 1,
        }
    }
    aligned
}

/// 为未直接对齐的参考字符在相邻已对齐锚点间线性插值时间。
fn char_timing(
    idx: usize,
    aligned: &[Option<usize>],
    whisper: &[TimedChar],
    duration_ms: u64,
) -> (u64, u64) {
    if let Some(w) = aligned[idx] {
        return (whisper[w].start_ms, whisper[w].end_ms);
    }
    let prev = (0..idx).rev().find_map(|k| aligned[k].map(|w| (k, w)));
    let next = (idx + 1..aligned.len()).find_map(|k| aligned[k].map(|w| (k, w)));
    let left_ms = prev.map_or(0, |(_, w)| whisper[w].end_ms);
    let right_ms = next.map_or(duration_ms, |(_, w)| whisper[w].start_ms);
    let left_idx = prev.map_or(0, |(k, _)| k as u64);
    let right_idx = next.map_or(aligned.len() as u64, |(k, _)| k as u64);
    let span = right_ms.saturating_sub(left_ms);
    let denom = (right_idx - left_idx).max(1);
    let start = left_ms.saturating_add(span * (idx as u64 - left_idx) / denom);
    let step = (span / denom).max(1);
    (start, start.saturating_add(step).min(duration_ms.max(start + 1)))
}

/// 用参考歌词校正时间轴：保留 Whisper 词级时间，按参考文本重写行/词。
/// 对齐质量不足时返回 `None`，由调用方保留原时间轴。
pub fn align_to_reference(timeline: &Timeline, reference: &str) -> Option<Timeline> {
    let ref_lines = parse_reference_lyrics(reference);
    let (ref_chars, ranges) = flatten_reference(&ref_lines);
    let whisper = flatten_timeline(timeline);
    if ref_chars.is_empty()
        || whisper.is_empty()
        || ref_chars.len() > MAX_ALIGN_CHARS
        || whisper.len() > MAX_ALIGN_CHARS
    {
        return None;
    }
    let aligned = align_chars(&ref_chars, &whisper);
    let exact = aligned
        .iter()
        .enumerate()
        .filter(|(i, a)| a.map_or(false, |w| whisper[w].ch == ref_chars[*i]))
        .count();
    if (exact as f32 / ref_chars.len() as f32) < MIN_MATCH_RATIO {
        return None;
    }

    let duration_ms = timeline.duration_ms;
    let mut lines = Vec::with_capacity(ref_lines.len());
    let mut prev_end = 0u64;
    let mut char_idx = 0usize;
    for (line_no, raw_line) in ref_lines.iter().enumerate() {
        let (lo, hi) = ranges[line_no];
        let mut words: Vec<LyricWord> = Vec::new();
        for c in raw_line.chars() {
            if normalize_char(c).is_none() {
                if c.is_whitespace() || c.is_control() {
                    continue;
                }
                // 标点附到前一个词，不单独占时间。
                if let Some(last) = words.last_mut() {
                    last.text.push(c);
                }
                continue;
            }
            let (mut start, mut end) = char_timing(char_idx, &aligned, &whisper, duration_ms);
            char_idx += 1;
            if start < prev_end {
                start = prev_end;
            }
            if end <= start {
                end = (start + 1).min(duration_ms.max(start + 1));
            }
            if start > duration_ms {
                start = duration_ms.saturating_sub(1);
            }
            if end > duration_ms {
                end = duration_ms;
            }
            prev_end = end;
            words.push(LyricWord {
                text: c.to_string(),
                start_ms: start,
                end_ms: end,
                reviewed: false,
            });
        }
        if words.is_empty() {
            continue;
        }
        let start_ms = words.first().expect("words 非空").start_ms;
        let end_ms = words.last().expect("words 非空").end_ms;
        let text = words.iter().map(|w| w.text.as_str()).collect();
        lines.push(LyricLine {
            id: format!("l{}", lines.len() + 1),
            start_ms,
            end_ms,
            text,
            words,
        });
        // 保护：ranges 与 raw_line 的归一化字符数一致，char_idx 应落在 [lo, hi]。
        debug_assert!(char_idx <= hi && lo <= hi);
    }
    if lines.is_empty() {
        return None;
    }
    Some(Timeline {
        version: timeline.version,
        language: timeline.language.clone(),
        duration_ms,
        offset_ms: timeline.offset_ms,
        lines,
    })
}

/// 若工作目录存在 `reference-lyrics.txt`，用参考歌词校正时间轴；对齐质量不足则保留原结果。
pub fn apply_reference_if_present(timeline: Timeline, work_dir: &Path) -> AppResult<Timeline> {
    let path = work_dir.join("reference-lyrics.txt");
    if !path.is_file() {
        return Ok(timeline);
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| AppError::Transcribe(format!("读取参考歌词失败: {e}")))?;
    Ok(align_to_reference(&timeline, &text).unwrap_or(timeline))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timeline_from(words: &[(&str, u64, u64)]) -> Timeline {
        let line = LyricLine {
            id: "l1".into(),
            start_ms: words.first().map_or(0, |w| w.1),
            end_ms: words.last().map_or(0, |w| w.2),
            text: words.iter().map(|w| w.0).collect(),
            words: words
                .iter()
                .map(|w| LyricWord {
                    text: w.0.into(),
                    start_ms: w.1,
                    end_ms: w.2,
                    reviewed: false,
                })
                .collect(),
        };
        Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 20_000,
            offset_ms: 0,
            lines: vec![line],
        }
    }

    #[test]
    fn parse_reference_ignores_metadata_and_copyright() {
        let text = "退出 - 夏婉安\n词:林佳凝\n曲:林佳凝\n(未经著作权人许可 不得翻唱翻录或使用)\n\n从靠近走到结局 告别的话不想听\n心之所想最终会成为过去\n";
        let lines = parse_reference_lyrics(text);
        assert_eq!(lines, vec!["从靠近走到结局 告别的话不想听", "心之所想最终会成为过去"]);
    }

    #[test]
    fn aligns_misheard_lyrics_and_keeps_word_timing() {
        let tl = timeline_from(&[
            ("從", 1_000, 1_200),
            ("靠", 1_200, 1_400),
            ("近", 1_400, 1_600),
            ("走", 1_600, 1_800),
            ("到", 1_800, 2_000),
            ("結", 2_000, 2_200),
            ("局", 2_200, 2_400),
            ("告", 2_500, 2_700),
            ("別", 2_700, 2_900),
            ("的", 2_900, 3_100),
            ("話", 3_100, 3_300),
            ("不", 3_300, 3_500),
            ("消", 3_500, 3_700),
            ("停", 3_700, 3_900),
            ("心", 4_000, 4_200),
            ("之", 4_200, 4_400),
            ("所", 4_400, 4_600),
            ("想", 4_600, 4_800),
        ]);
        let reference = "从靠近走到结局 告别的话不想听\n心之所想最终会成为过去\n";

        let aligned = align_to_reference(&tl, reference).expect("应成功对齐");

        assert_eq!(aligned.lines.len(), 2);
        assert_eq!(aligned.lines[0].text, "从靠近走到结局告别的话不想听");
        assert_eq!(aligned.lines[1].text, "心之所想最终会成为过去");
        assert_eq!(aligned.lines[0].start_ms, 1_000);
        let report = crate::validation::validate(&aligned, aligned.duration_ms);
        assert!(report.errors.is_empty(), "对齐后应通过校验: {report:?}");
    }

    #[test]
    fn rejects_unrelated_reference() {
        let tl = timeline_from(&[("你", 1_000, 1_500), ("好", 1_500, 2_000)]);
        assert!(align_to_reference(&tl, "明月几时有把酒问青天").is_none());
    }
}
