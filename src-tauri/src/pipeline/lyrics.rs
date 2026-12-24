use serde::{Deserialize, Serialize};

use crate::domain::timeline::{LyricLine, LyricWord, Timeline};

/// Whisper 输出的单个词级时间戳 token（时间单位为毫秒）。
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptToken {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    /// 所属 Whisper segment 序号，用于优先按 Whisper 自身段边界断行。
    #[serde(default)]
    pub segment_index: usize,
}

impl TranscriptToken {
    /// 构造属于默认 segment（0）的 token，便于测试与 FakeTranscriber 使用。
    pub fn new(text: impl Into<String>, start_ms: u64, end_ms: u64) -> Self {
        Self {
            text: text.into(),
            start_ms,
            end_ms,
            segment_index: 0,
        }
    }
}

/// 断行标点：句末/分句标点出现即视为自然断行点。
const LINE_BREAK_PUNCTUATION: &[char] = &[
    '，', '。', '！', '？', '、', '：', '；', '）', '」', '』', '…', '—',
    ',', '!', '?', ';', ':', '.', ')',
];
/// 相邻 token 间隔超过该值（毫秒）即断行。
const LINE_BREAK_GAP_MS: u64 = 700;
/// 单行最大视觉宽度（半角单位，对齐 karaoke-gen 的 max_line_length=36）。
/// CJK 全角字按 2.7 折算，约 13 汉字/行。
const MAX_LINE_DISPLAY_WIDTH: f32 = 36.0;
const CJK_WIDTH_RATIO: f32 = 2.7;
/// 单行最大时长（毫秒），兜底 Whisper 时间戳均分退化。
const MAX_LINE_DURATION_MS: u64 = 8_000;

fn ends_with_punctuation(text: &str) -> bool {
    text.chars()
        .last()
        .map_or(false, |c| LINE_BREAK_PUNCTUATION.contains(&c))
}

fn display_width(text: &str) -> f32 {
    text.chars()
        .map(|c| if c.is_ascii() { 1.0 } else { CJK_WIDTH_RATIO })
        .sum()
}

/// 零时长 token 向后延伸的上限（毫秒）：避免把标点/尾音 token 拉长吞掉整段间奏，
/// 也保证其后仍能按真实停顿正常断行。
const ZERO_DURATION_MAX_MS: u64 = 100;

/// 修复 Whisper 常见的零时长 / 倒置 / 越界 / 非单调 token 时间戳，
/// 保证每个 token 满足 `start < end`、位于 `[0, duration_ms]` 内且起点单调非递减。
fn normalize_token_spans(tokens: &mut [TranscriptToken], duration_ms: u64) {
    let mut prev_end = 0u64;
    for i in 0..tokens.len() {
        let start = tokens[i].start_ms.min(duration_ms).max(prev_end);
        let orig_end = tokens[i].end_ms.min(duration_ms);
        let mut end = if orig_end > start {
            orig_end
        } else {
            // 优先延伸到下一个 token 的起点（上限 ZERO_DURATION_MAX_MS）；否则至少保留 1ms。
            let next_start = tokens.get(i + 1).map(|t| t.start_ms.min(duration_ms));
            match next_start {
                Some(ns) if ns > start => ns.min(start.saturating_add(ZERO_DURATION_MAX_MS)),
                _ => start.saturating_add(1),
            }
        };
        if end > duration_ms {
            end = duration_ms;
        }
        if end <= start {
            // 已贴着音频末尾（start == duration_ms），改为回退起点 1ms。
            tokens[i].start_ms = duration_ms.saturating_sub(1);
            end = duration_ms;
        } else {
            tokens[i].start_ms = start;
        }
        tokens[i].end_ms = end;
        prev_end = end;
    }
}

/// 在超宽/超时行内选择最佳切点（返回 `split`，左半 `[..split]` 成行，右半保留）。
///
/// 候选切点均要求左半满足宽度与时长约束；打分优先「标点结尾」，其次「词间空隙更大」，
/// 最后「更接近满载」，全程按 token 切分，不会切断词。
fn best_split_index(current: &[TranscriptToken]) -> usize {
    let start_ms = current[0].start_ms;
    let mut width = 0.0f32;
    let mut best: Option<(u8, u64, usize)> = None;
    for i in 1..current.len() {
        width += display_width(&current[i - 1].text);
        let span = current[i - 1].end_ms.saturating_sub(start_ms);
        if width > MAX_LINE_DISPLAY_WIDTH || span > MAX_LINE_DURATION_MS {
            break;
        }
        let prev = &current[i - 1];
        let gap = current[i].start_ms.saturating_sub(prev.end_ms);
        let priority = u8::from(ends_with_punctuation(&prev.text));
        let key = (priority, gap, i);
        if best.map_or(true, |previous| key > previous) {
            best = Some(key);
        }
    }
    best.map_or(1, |(_, _, i)| i)
}

/// 把一组 token 收成一行：首尾 token 决定行边界，文本为所有词拼接，词默认待校对。
fn flush_line(lines: &mut Vec<LyricLine>, tokens: Vec<TranscriptToken>) {
    if tokens.is_empty() {
        return;
    }
    let start_ms = tokens.iter().map(|t| t.start_ms).min().unwrap_or(0);
    let end_ms = tokens.iter().map(|t| t.end_ms).max().unwrap_or(start_ms);
    let text = tokens.iter().map(|t| t.text.as_str()).collect::<String>();
    let words = tokens
        .into_iter()
        .map(|t| LyricWord {
            text: t.text,
            start_ms: t.start_ms,
            end_ms: t.end_ms,
            reviewed: false,
        })
        .collect();
    lines.push(LyricLine {
        id: format!("l{}", lines.len() + 1),
        start_ms,
        end_ms,
        text,
        words,
    });
}

/// 把 token 序列归一化为带行/词边界的 Timeline 初稿。
pub fn tokens_to_timeline(mut tokens: Vec<TranscriptToken>, duration_ms: u64) -> Timeline {
    normalize_token_spans(&mut tokens, duration_ms);
    let mut lines: Vec<LyricLine> = Vec::new();
    let mut current: Vec<TranscriptToken> = Vec::new();

    for token in tokens {
        if let Some(prev) = current.last() {
            let gap = token.start_ms.saturating_sub(prev.end_ms);
            if gap > LINE_BREAK_GAP_MS
                || ends_with_punctuation(&prev.text)
                || prev.segment_index != token.segment_index
            {
                flush_line(&mut lines, std::mem::take(&mut current));
            }
        }
        current.push(token);
        // 硬约束兜底：即便无标点、无停顿且时间戳均分，也不允许超宽/超长行。
        if current.len() > 1 {
            let width: f32 = current.iter().map(|t| display_width(&t.text)).sum();
            let span = current
                .last()
                .expect("current 非空")
                .end_ms
                .saturating_sub(current[0].start_ms);
            if width > MAX_LINE_DISPLAY_WIDTH || span > MAX_LINE_DURATION_MS {
                let split = best_split_index(&current);
                let rest = current.split_off(split);
                flush_line(&mut lines, current);
                current = rest;
            }
        }
    }
    flush_line(&mut lines, current);

    Timeline {
        version: 1,
        language: "zh".to_string(),
        duration_ms,
        offset_ms: 0,
        lines,
    }
}

#[cfg(test)]
mod tokens_to_timeline_tests {
    use super::*;

    fn token(text: &str, start_ms: u64, end_ms: u64) -> TranscriptToken {
        TranscriptToken::new(text, start_ms, end_ms)
    }

    #[test]
    fn splits_on_long_gap() {
        let tokens = vec![
            token("你", 0, 200),
            token("好", 200, 400),
            token("世", 1200, 1400), // 与前一 token 间隔 800ms > 700ms
            token("界", 1400, 1600),
        ];

        let timeline = tokens_to_timeline(tokens, 60_000);

        assert_eq!(timeline.lines.len(), 2, "长间隔应断行");
        assert_eq!(timeline.lines[0].id, "l1");
        assert_eq!(timeline.lines[0].text, "你好");
        assert_eq!((timeline.lines[0].start_ms, timeline.lines[0].end_ms), (0, 400));
        assert_eq!(timeline.lines[1].id, "l2");
        assert_eq!(timeline.lines[1].text, "世界");
        assert_eq!(
            (timeline.lines[1].start_ms, timeline.lines[1].end_ms),
            (1200, 1600)
        );
    }

    #[test]
    fn splits_on_punctuation() {
        let tokens = vec![
            token("你好，", 0, 300),
            token("世界", 400, 700),
            token("！", 700, 750),
        ];

        let timeline = tokens_to_timeline(tokens, 60_000);

        assert_eq!(timeline.lines.len(), 2, "前 token 以标点结尾应断行");
        assert_eq!(timeline.lines[0].text, "你好，");
        assert_eq!(timeline.lines[1].text, "世界！");
    }

    #[test]
    fn empty_tokens_yields_empty_timeline() {
        let timeline = tokens_to_timeline(vec![], 60_000);

        assert!(timeline.lines.is_empty());
        assert_eq!(timeline.duration_ms, 60_000);
        assert_eq!(timeline.language, "zh");
        assert_eq!(timeline.version, 1);
    }

    #[test]
    fn word_reviewed_defaults_false() {
        let timeline = tokens_to_timeline(vec![token("你", 0, 200)], 1000);

        assert!(!timeline.lines[0].words[0].reviewed, "ASR 初稿词应待校对");
    }

    #[test]
    fn zero_duration_token_borrows_next_start() {
        // 标点/尾音 token 常见 t0 == t1。
        let tokens = vec![
            token("你", 100, 100),
            token("好", 150, 300),
            token("，", 300, 300),
        ];

        let timeline = tokens_to_timeline(tokens, 60_000);

        let words = &timeline.lines[0].words;
        assert_eq!((words[0].start_ms, words[0].end_ms), (100, 150));
        assert_eq!((words[1].start_ms, words[1].end_ms), (150, 300));
        // 行尾零时长 token 无后继可借，至少保留 1ms。
        assert_eq!((words[2].start_ms, words[2].end_ms), (300, 301));
        assert_eq!(
            (timeline.lines[0].start_ms, timeline.lines[0].end_ms),
            (100, 301)
        );
    }

    #[test]
    fn zero_duration_tokens_at_audio_end_stay_in_bounds() {
        let tokens = vec![token("歌", 1000, 1000)];

        let timeline = tokens_to_timeline(tokens, 1000);

        let word = &timeline.lines[0].words[0];
        assert_eq!((word.start_ms, word.end_ms), (999, 1000));
        assert!(word.start_ms < word.end_ms);
        let report = crate::validation::validate(&timeline, timeline.duration_ms);
        assert!(report.errors.is_empty(), "修复后应通过校验: {report:?}");
    }

    #[test]
    fn inverted_token_spans_are_repaired() {
        let tokens = vec![token("甲", 500, 400), token("乙", 500, 700)];

        let timeline = tokens_to_timeline(tokens, 60_000);

        let words = &timeline.lines[0].words;
        // 倒置 token 的后继起点与自身相同，无法借用，至少保留 1ms；
        // 下一词起点顺延到前词终点，保证词时间单调非递减。
        assert_eq!((words[0].start_ms, words[0].end_ms), (500, 501));
        assert_eq!((words[1].start_ms, words[1].end_ms), (501, 700));
    }

    #[test]
    fn zero_duration_token_does_not_swallow_long_gap() {
        // 行尾标点零时长，且后面跟着一段长间奏：标点只延伸 100ms，间奏仍能触发断行。
        let tokens = vec![
            token("你", 0, 200),
            token("，", 200, 200),
            token("世", 2000, 2200),
        ];

        let timeline = tokens_to_timeline(tokens, 60_000);

        assert_eq!(timeline.lines.len(), 2);
        let punct = &timeline.lines[0].words[1];
        assert_eq!((punct.start_ms, punct.end_ms), (200, 300));
        assert_eq!(timeline.lines[1].start_ms, 2000);
    }

    #[test]
    fn timeline_with_zero_duration_tokens_passes_validation() {
        let tokens = vec![
            token("你", 0, 200),
            token("好", 200, 200),
            token("，", 200, 200),
            token("世", 1000, 1000),
            token("界", 1000, 1000),
        ];

        let timeline = tokens_to_timeline(tokens, 5_000);

        let report = crate::validation::validate(&timeline, timeline.duration_ms);
        assert!(report.errors.is_empty(), "零时长 token 不应导致校验失败: {report:?}");
    }

    #[test]
    fn long_unpunctuated_tokens_are_hard_broken_into_bounded_lines() {
        // 复刻《退出》实测特征：无标点、相邻间隔 40ms、单字 token 时长接近窗口均分。
        let chars: Vec<char> = "從靠近走到就輕易告別的花無效地情節索性最重回重回過去沒人忘的感情變得快也無需遲你心變得一人一秒太多人太多難聽太多不可理喻的歌聲在耳邊環繞"
            .chars()
            .collect();
        let mut tokens = Vec::new();
        let mut t = 29_870u64;
        for c in &chars {
            tokens.push(token(&c.to_string(), t, t + 700));
            t += 740;
        }
        let duration_ms = 366_900;

        let timeline = tokens_to_timeline(tokens, duration_ms);

        assert!(
            timeline.lines.len() >= 3,
            "无标点长歌词必须硬断行，实际 {} 行",
            timeline.lines.len()
        );
        for line in &timeline.lines {
            let span = line.end_ms - line.start_ms;
            assert!(
                span <= 8_000,
                "行 {} 时长 {}ms 超过 8s: {}",
                line.id,
                span,
                line.text
            );
            let width: f32 = line
                .text
                .chars()
                .map(|c| if c.is_ascii() { 1.0 } else { 2.7 })
                .sum();
            assert!(
                width <= 36.0,
                "行 {} 视觉宽度 {width} 超过 36: {}",
                line.id,
                line.text
            );
        }
        let report = crate::validation::validate(&timeline, duration_ms);
        assert!(report.errors.is_empty(), "校验应无 ERROR: {report:?}");
        assert_eq!(
            timeline.lines.iter().map(|l| l.words.len()).sum::<usize>(),
            chars.len(),
            "硬断行不得丢词"
        );
    }

    #[test]
    fn segment_boundaries_take_precedence_over_soft_breaks() {
        // 两个 Whisper segment 之间无标点、无长间隔，仍应优先在 segment 边界断行。
        let tokens = vec![
            TranscriptToken { text: "你".into(), start_ms: 0, end_ms: 200, segment_index: 0 },
            TranscriptToken { text: "好".into(), start_ms: 200, end_ms: 400, segment_index: 0 },
            TranscriptToken { text: "世".into(), start_ms: 400, end_ms: 600, segment_index: 1 },
            TranscriptToken { text: "界".into(), start_ms: 600, end_ms: 800, segment_index: 1 },
        ];

        let timeline = tokens_to_timeline(tokens, 10_000);

        assert_eq!(timeline.lines.len(), 2, "应按 Whisper segment 边界断行");
        assert_eq!(timeline.lines[0].text, "你好");
        assert_eq!(timeline.lines[1].text, "世界");
    }

    #[test]
    fn out_of_bounds_and_non_monotonic_tokens_are_sanitized() {
        let tokens = vec![
            token("甲", 500, 400),      // 倒置
            token("乙", 300, 600),      // 非单调：起点早于前词
            token("丙", 600, 700),
            token("丁", 9_900, 10_500), // 越界
        ];

        let timeline = tokens_to_timeline(tokens, 10_000);

        let report = crate::validation::validate(&timeline, timeline.duration_ms);
        assert!(report.errors.is_empty(), "越界/倒置应被修复: {report:?}");
        let words: Vec<_> = timeline
            .lines
            .iter()
            .flat_map(|l| l.words.as_slice())
            .collect();
        for pair in words.windows(2) {
            assert!(
                pair[1].start_ms >= pair[0].start_ms,
                "词起点应单调非递减: {:?} -> {:?}",
                pair[0],
                pair[1]
            );
        }
    }
}
