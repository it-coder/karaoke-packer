use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    pub version: u32,
    pub language: String,
    pub duration_ms: u64,
    pub offset_ms: i64,
    pub lines: Vec<LyricLine>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub id: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub words: Vec<LyricWord>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LyricWord {
    pub text: String,
    pub start_ms: u64,
    pub end_ms: u64,
    #[serde(default)]
    pub reviewed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(text: &str, start_ms: u64, end_ms: u64, reviewed: bool) -> LyricWord {
        LyricWord {
            text: text.to_string(),
            start_ms,
            end_ms,
            reviewed,
        }
    }

    #[test]
    fn timeline_json_roundtrip() {
        let timeline = Timeline {
            version: 1,
            language: "zh".to_string(),
            duration_ms: 234_560,
            offset_ms: -120,
            lines: vec![LyricLine {
                id: "l1".to_string(),
                start_ms: 8_200,
                end_ms: 14_600,
                text: "青藏高原".to_string(),
                words: vec![
                    word("青", 8_200, 9_300, true),
                    word("藏", 9_300, 10_600, false),
                ],
            }],
        };

        let json = serde_json::to_string(&timeline).expect("serialize timeline");
        assert!(
            json.contains("\"durationMs\""),
            "JSON 缺少 durationMs: {json}"
        );
        assert!(
            json.contains("\"offsetMs\""),
            "JSON 缺少 offsetMs: {json}"
        );

        let restored: Timeline = serde_json::from_str(&json).expect("deserialize timeline");
        assert_eq!(timeline, restored);
    }

    #[test]
    fn reviewed_defaults_false() {
        let json = r#"{
            "version": 1,
            "language": "zh",
            "durationMs": 10000,
            "offsetMs": 0,
            "lines": [{
                "id": "l1",
                "startMs": 100,
                "endMs": 200,
                "text": "歌",
                "words": [{ "text": "歌", "startMs": 100, "endMs": 200 }]
            }]
        }"#;

        let timeline: Timeline =
            serde_json::from_str(json).expect("deserialize timeline without reviewed");
        assert!(!timeline.lines[0].words[0].reviewed);
    }
}
