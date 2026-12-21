use serde::Serialize;

use crate::domain::timeline::Timeline;

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct ValidationReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

/// 校验时间轴：ERROR 阻断打包，WARNING 仅提示。
/// `reviewed` 校对状态不参与校验。
pub fn validate(timeline: &Timeline, duration_ms: u64) -> ValidationReport {
    let mut report = ValidationReport::default();
    let offset = timeline.offset_ms as i128;
    let limit = duration_ms as i128;

    for (line_index, line) in timeline.lines.iter().enumerate() {
        let label = format!("line {} ({})", line_index, line.id);

        if line.start_ms >= line.end_ms {
            report.errors.push(format!("{label}: start >= end"));
        }
        if line.text.trim().is_empty() {
            report.errors.push(format!("{label}: empty text"));
        }
        if line.words.is_empty() {
            report.warnings.push(format!("{label}: no words"));
        }
        if line.end_ms.saturating_sub(line.start_ms) > 15_000 {
            report.warnings.push(format!("{label}: duration exceeds 15s"));
        }

        let mut bounds = vec![(line.start_ms as i128 + offset, "start"), (line.end_ms as i128 + offset, "end")];
        for (word_index, word) in line.words.iter().enumerate() {
            let word_label = format!("{label} word {word_index}");
            if word.start_ms >= word.end_ms {
                report.errors.push(format!("{word_label}: start >= end"));
            }
            if word.text.trim().is_empty() {
                report.errors.push(format!("{word_label}: empty text"));
            }
            bounds.push((word.start_ms as i128 + offset, "word start"));
            bounds.push((word.end_ms as i128 + offset, "word end"));
        }
        for (value, kind) in bounds {
            if value < 0 || value > limit {
                report.errors.push(format!("{label}: {kind} out of bounds after offset"));
            }
        }
    }

    let mut ordered: Vec<_> = timeline
        .lines
        .iter()
        .map(|line| (line.start_ms, line.end_ms, line.id.as_str()))
        .collect();
    ordered.sort_by_key(|&(start, end, _)| (start, end));
    for pair in ordered.windows(2) {
        let (_, previous_end, previous_id) = pair[0];
        let (current_start, _, current_id) = pair[1];
        if current_start < previous_end {
            report.errors.push(format!(
                "line {previous_id} overlaps line {current_id}"
            ));
        }
    }

    let adjusted: Vec<(i128, i128)> = timeline
        .lines
        .iter()
        .flat_map(|line| line.words.iter())
        .map(|word| {
            (
                word.start_ms as i128 + offset,
                word.end_ms as i128 + offset,
            )
        })
        .collect();
    if let Some(first_start) = adjusted.iter().map(|&(start, _)| start).min() {
        if first_start > 3_000 {
            report
                .warnings
                .push("first word starts more than 3s after audio start".into());
        }
    }
    if let Some(last_end) = adjusted.iter().map(|&(_, end)| end).max() {
        if limit - last_end > 3_000 {
            report
                .warnings
                .push("last word ends more than 3s before audio end".into());
        }
    }

    report
}

#[cfg(test)]
mod tests {
    use crate::domain::timeline::{LyricLine, LyricWord, Timeline};

    fn word(text: &str, start_ms: u64, end_ms: u64) -> LyricWord {
        LyricWord {
            text: text.into(),
            start_ms,
            end_ms,
            reviewed: false,
        }
    }

    fn line(id: &str, start_ms: u64, end_ms: u64, words: Vec<LyricWord>) -> LyricLine {
        LyricLine {
            id: id.into(),
            start_ms,
            end_ms,
            text: words.iter().map(|w| w.text.as_str()).collect(),
            words,
        }
    }

    fn timeline(offset_ms: i64, lines: Vec<LyricLine>) -> Timeline {
        Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 10_000,
            offset_ms,
            lines,
        }
    }

    mod validate_tests {
        use super::*;
        use crate::validation::validate;

        #[test]
        fn rejects_overlapping_lines() {
            let tl = timeline(
                0,
                vec![
                    line("l1", 1_000, 3_000, vec![word("你", 1_000, 3_000)]),
                    line("l2", 2_500, 4_000, vec![word("好", 2_500, 4_000)]),
                ],
            );

            let report = validate(&tl, tl.duration_ms);

            assert!(
                report.errors.iter().any(|e| e.contains("overlap")),
                "应报告行重叠: {report:?}"
            );
        }

        #[test]
        fn accepts_valid_timeline() {
            let tl = timeline(
                0,
                vec![line("l1", 2_000, 8_000, vec![word("你好", 2_000, 8_000)])],
            );

            let report = validate(&tl, tl.duration_ms);

            assert!(report.errors.is_empty(), "合法时间轴不应有 ERROR: {report:?}");
            assert!(report.warnings.is_empty(), "合法时间轴不应有 WARNING: {report:?}");
        }

        #[test]
        fn offset_applied_for_bounds_check() {
            let tl = timeline(
                500,
                vec![line("l1", 9_000, 9_800, vec![word("歌", 9_000, 9_800)])],
            );

            let report = validate(&tl, tl.duration_ms);

            assert!(
                report.errors.iter().any(|e| e.contains("bounds")),
                "offset 后越界应报错: {report:?}"
            );
        }

        #[test]
        fn negative_offset_is_applied_and_can_go_out_of_bounds() {
            // 负值 offset 也参与边界计算：整体前移后越过 0 应报错。
            let tl = timeline(
                -500,
                vec![line("l1", 1_000, 2_000, vec![word("歌", 1_000, 2_000)])],
            );
            let report = validate(&tl, tl.duration_ms);
            assert!(report.errors.is_empty(), "前移 500ms 后仍在界内: {report:?}");

            let too_early = timeline(
                -2_000,
                vec![line("l1", 1_000, 2_000, vec![word("歌", 1_000, 2_000)])],
            );
            let report = validate(&too_early, too_early.duration_ms);
            assert!(
                report.errors.iter().any(|e| e.contains("bounds")),
                "负值 offset 前移越界应报错: {report:?}"
            );
        }

        #[test]
        fn rejects_empty_word_text() {
            let tl = timeline(0, vec![line("l1", 1_000, 3_000, vec![word("", 1_000, 3_000)])]);

            let report = validate(&tl, tl.duration_ms);

            assert!(
                report.errors.iter().any(|e| e.contains("empty") && e.contains("word")),
                "空词文本应报错: {report:?}"
            );
        }
    }

    #[test]
    fn rejects_invalid_line_and_word_ranges() {
        let tl = timeline(
            0,
            vec![LyricLine {
                id: "l1".into(),
                start_ms: 3_000,
                end_ms: 3_000,
                text: "".into(),
                words: vec![LyricWord {
                    text: "字".into(),
                    start_ms: 6_000,
                    end_ms: 5_000,
                    reviewed: true,
                }],
            }],
        );

        let report = crate::validation::validate(&tl, tl.duration_ms);

        assert!(report.errors.iter().any(|e| e.contains("line") && e.contains("start >= end")));
        assert!(report.errors.iter().any(|e| e.contains("word") && e.contains("start >= end")));
        assert!(report.errors.iter().any(|e| e.contains("empty text") && !e.contains("word")));
    }

    #[test]
    fn warns_on_empty_words_and_long_line() {
        let tl = timeline(0, vec![LyricLine {
            id: "l1".into(),
            start_ms: 1_000,
            end_ms: 17_000,
            text: "歌".into(),
            words: vec![],
        }]);

        let report = crate::validation::validate(&tl, 30_000);

        assert!(report.errors.is_empty(), "无词只警告不阻断: {report:?}");
        assert!(report.warnings.iter().any(|w| w.contains("no words")));
        assert!(report.warnings.iter().any(|w| w.contains("15s")));
    }

    #[test]
    fn warns_on_edge_gaps() {
        let tl = timeline(0, vec![line("l1", 5_000, 6_000, vec![word("歌", 5_000, 6_000)])]);

        let report = crate::validation::validate(&tl, 20_000);

        assert!(report.warnings.iter().any(|w| w.contains("first word")));
        assert!(report.warnings.iter().any(|w| w.contains("last word")));
    }

    #[test]
    fn reviewed_status_does_not_affect_report() {
        let mut a = timeline(0, vec![line("l1", 500, 1_000, vec![word("歌", 500, 1_000)])]);
        let mut b = a.clone();
        a.lines[0].words[0].reviewed = true;
        b.lines[0].words[0].reviewed = false;

        assert_eq!(
            crate::validation::validate(&a, a.duration_ms),
            crate::validation::validate(&b, b.duration_ms)
        );
    }
}
