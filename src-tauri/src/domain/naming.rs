use std::path::Path;
use std::time::SystemTime;

use chrono::{DateTime, Local};

pub const UNTITLED: &str = "未命名";
pub const UNKNOWN_ARTIST: &str = "未知歌手";

/// 清洗用于文件名/目录名的片段：替换跨平台非法字符与控制字符、压缩空白、限长。
pub fn sanitize_segment(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut last_sep = false;
    for ch in raw.chars().take(120) {
        let sep = if ch.is_control()
            || matches!(
                ch,
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                    | '\u{FF1A}' | '\u{FF0F}' | '\u{FF3C}' | '\u{FF5C}'
                    | '\u{FF1F}' | '\u{FF0A}' | '\u{FF02}' | '\u{FF1C}' | '\u{FF1E}'
            )
        {
            Some('_')
        } else if ch.is_whitespace() {
            Some(' ')
        } else {
            None
        };
        if let Some(sep) = sep {
            if !out.is_empty() && !last_sep {
                out.push(sep);
                last_sep = true;
            }
        } else {
            out.push(ch);
            last_sep = false;
        }
        if out.chars().count() >= 80 {
            break;
        }
    }
    let cleaned = out.trim().trim_end_matches(['.', ' ']).trim();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned.to_string()
    }
}

/// 统一的「歌名 - 歌手」标签，任务目录与导出文件共用。
pub fn song_label(title: &str, artist: &str) -> String {
    format!(
        "{} - {}",
        sanitize_segment(title, UNTITLED),
        sanitize_segment(artist, UNKNOWN_ARTIST)
    )
}

/// 为项目目录生成唯一名称：同名歌曲+歌手时追加 ` (2)`、` (3)`...
/// `exclude` 用于配置更新时允许保留当前目录名。
pub fn unique_dir_name(
    projects_root: &Path,
    title: &str,
    artist: &str,
    exclude: Option<&str>,
) -> String {
    let base = song_label(title, artist);
    let mut candidate = base.clone();
    let mut seq = 2;
    while candidate != exclude.unwrap_or("") && projects_root.join(&candidate).exists() {
        candidate = format!("{base} ({seq})");
        seq += 1;
    }
    candidate
}

/// 导出文件名：`<歌名> - <歌手> - <YYYYMMDD-HHMMSS>.kpkg`，同秒重复时追加序号。
pub fn package_file_name(title: &str, artist: &str, dir: &Path, now: DateTime<Local>) -> String {
    let base = song_label(title, artist);
    let stamp = now.format("%Y%m%d-%H%M%S");
    let mut candidate = format!("{base} - {stamp}.kpkg");
    let mut seq = 2;
    while dir.join(&candidate).exists() {
        candidate = format!("{base} - {stamp} ({seq}).kpkg");
        seq += 1;
    }
    candidate
}

/// 取项目 work 目录中最近一次打包产物（该目录仅属于当前项目，允许标题变更后旧包仍在）。
pub fn latest_package_in_dir(dir: &Path) -> Option<String> {
    latest_package(dir, |name| name.ends_with(".kpkg"))
}

/// 共享导出目录中，匹配「当前歌名 - 歌手 - 时间戳」或旧 `<project_id>.kpkg` 的最新包。
pub fn latest_package_matching(dir: &Path, project_id: &str, title: &str, artist: &str) -> Option<String> {
    let prefix = format!("{} - ", song_label(title, artist));
    latest_package(dir, |name| name.ends_with(".kpkg") && name.starts_with(&prefix))
        .or_else(|| latest_package(dir, |name| name == format!("{project_id}.kpkg")))
}

fn latest_package(dir: &Path, predicate: impl Fn(&str) -> bool) -> Option<String> {
    let mut best: Option<(SystemTime, String)> = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !predicate(&name) {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        if best.as_ref().map_or(true, |(t, _)| modified > *t) {
            best = Some((modified, name));
        }
    }
    best.map(|(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn sanitize_segment_replaces_illegal_chars_and_falls_back_when_empty() {
        assert_eq!(sanitize_segment("退出：原唱 / 夏(婉安)?", "未命名"), "退出_原唱 夏(婉安)_");
        assert_eq!(sanitize_segment("  ...  ", "未命名"), "未命名");
        assert_eq!(sanitize_segment("  A  B  ", "未知歌手"), "A B");
    }

    #[test]
    fn song_label_uses_title_and_artist_with_fallbacks() {
        assert_eq!(song_label("退出", "夏婉安"), "退出 - 夏婉安");
        assert_eq!(song_label("", ""), "未命名 - 未知歌手");
    }

    #[test]
    fn unique_dir_name_suffixes_duplicates_and_allows_exclude() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        assert_eq!(unique_dir_name(root, "退出", "夏婉安", None), "退出 - 夏婉安");
        std::fs::create_dir(root.join("退出 - 夏婉安")).unwrap();
        assert_eq!(unique_dir_name(root, "退出", "夏婉安", None), "退出 - 夏婉安 (2)");
        assert_eq!(
            unique_dir_name(root, "退出", "夏婉安", Some("退出 - 夏婉安")),
            "退出 - 夏婉安"
        );
    }

    #[test]
    fn package_file_name_includes_timestamp_and_avoids_collision() {
        let tmp = tempfile::tempdir().unwrap();
        let now = Local.with_ymd_and_hms(2026, 12, 25, 16, 30, 5).unwrap();
        assert_eq!(
            package_file_name("退出", "夏婉安", tmp.path(), now),
            "退出 - 夏婉安 - 20261225-163005.kpkg"
        );
        std::fs::write(tmp.path().join("退出 - 夏婉安 - 20261225-163005.kpkg"), b"x").unwrap();
        assert_eq!(
            package_file_name("退出", "夏婉安", tmp.path(), now),
            "退出 - 夏婉安 - 20261225-163005 (2).kpkg"
        );
    }

    #[test]
    fn latest_package_matching_supports_new_and_legacy_names() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(latest_package_matching(tmp.path(), "p1", "退出", "夏婉安"), None);
        std::fs::write(tmp.path().join("p1.kpkg"), b"old").unwrap();
        assert_eq!(
            latest_package_matching(tmp.path(), "p1", "退出", "夏婉安").as_deref(),
            Some("p1.kpkg")
        );
        std::fs::write(tmp.path().join("退出 - 夏婉安 - 20261225-163005.kpkg"), b"new").unwrap();
        assert_eq!(
            latest_package_matching(tmp.path(), "p1", "退出", "夏婉安").as_deref(),
            Some("退出 - 夏婉安 - 20261225-163005.kpkg")
        );
        // 其他歌曲的包不应匹配
        std::fs::write(tmp.path().join("青藏高原 - 李娜 - 20261226-000000.kpkg"), b"other").unwrap();
        assert_ne!(
            latest_package_matching(tmp.path(), "p1", "退出", "夏婉安").as_deref(),
            Some("青藏高原 - 李娜 - 20261226-000000.kpkg")
        );
    }
}
