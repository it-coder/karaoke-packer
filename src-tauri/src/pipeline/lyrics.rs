use serde::{Deserialize, Serialize};

use crate::domain::timeline::{LyricLine, LyricWord, Timeline};

/// Whisper 输出的单个词级时间戳 token（时间单位为毫秒）。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptToken {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// 断行标点：句末标点出现即视为一行结束。
const LINE_BREAK_PUNCTUATION: &[char] = &['，', '。', '！', '？', ',', '!', '?', ';', '；'];
/// 相邻 token 间隔超过该值（毫秒）即断行。
const LINE_BREAK_GAP_MS: u64 = 700;

fn ends_with_punctuation(text: &str) -> bool {
    text.chars()
        .last()
        .map_or(false, |c| LINE_BREAK_PUNCTUATION.contains(&c))
}

/// 零时长 token 向后延伸的上限（毫秒）：避免把标点/尾音 token 拉长吞掉整段间奏，
/// 也保证其后仍能按真实停顿正常断行。
const ZERO_DURATION_MAX_MS: u64 = 100;

/// 修复 Whisper 常见的零时长 / 倒置 token 时间戳（如标点 token 的 t0 == t1），
/// 保证每个 token 满足 `start < end` 且位于 `[0, duration_ms]` 内。
fn normalize_token_spans(tokens: &mut [TranscriptToken], duration_ms: u64) {
    let n = tokens.len();
    for i in 0..n {
        let start = tokens[i].start_ms.min(duration_ms);
        let end = tokens[i].end_ms.min(duration_ms);
        tokens[i].start_ms = start;
        if end > start {
            tokens[i].end_ms = end;
            continue;
        }
        // 优先延伸到下一个 token 的起点（上限 ZERO_DURATION_MAX_MS）；否则至少保留 1ms。
        let next_start = tokens.get(i + 1).map(|t| t.start_ms.min(duration_ms));
        let mut fixed_end = match next_start {
            Some(ns) if ns > start => ns.min(start.saturating_add(ZERO_DURATION_MAX_MS)),
            _ => start.saturating_add(1),
        };
        if fixed_end > duration_ms {
            // 已贴着音频末尾（start == duration_ms），改为回退起点 1ms。
            tokens[i].start_ms = duration_ms.saturating_sub(1);
            fixed_end = duration_ms;
        }
        tokens[i].end_ms = fixed_end;
    }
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
            if gap > LINE_BREAK_GAP_MS || ends_with_punctuation(&prev.text) {
                flush_line(&mut lines, std::mem::take(&mut current));
            }
        }
        current.push(token);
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
        TranscriptToken {
            text: text.to_string(),
            start_ms,
            end_ms,
        }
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
        // 倒置 token 的后继起点与自身相同，无法借用，至少保留 1ms。
        assert_eq!((words[0].start_ms, words[0].end_ms), (500, 501));
        assert_eq!((words[1].start_ms, words[1].end_ms), (500, 700));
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
}
