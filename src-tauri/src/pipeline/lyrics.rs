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

/// 把一组 token 收成一行：首尾 token 决定行边界，文本为所有词拼接，词默认待校对。
fn flush_line(lines: &mut Vec<LyricLine>, tokens: Vec<TranscriptToken>) {
    if tokens.is_empty() {
        return;
    }
    let start_ms = tokens.first().map(|t| t.start_ms).unwrap_or(0);
    let end_ms = tokens.last().map(|t| t.end_ms).unwrap_or(0);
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
pub fn tokens_to_timeline(tokens: Vec<TranscriptToken>, duration_ms: u64) -> Timeline {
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
}
