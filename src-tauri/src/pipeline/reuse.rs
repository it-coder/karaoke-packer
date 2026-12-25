//! 流程产物复用（断点续跑）判定。
//!
//! 每个步骤在落盘产物旁写一份轻量 `*.meta.json` 记录输入指纹（路径、大小、mtime）。
//! 再次执行时指纹一致且产物完整，则跳过该步骤，直接复用既有产物。

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::domain::timeline::Timeline;
use crate::error::AppResult;

const INPUT_WAV: &str = "input.wav";
const INPUT_META: &str = "input.meta.json";
const SPLIT_META: &str = "split.meta.json";
const TRANSCRIBE_META: &str = "transcribe.meta.json";
const TIMELINE: &str = "timeline.json";
const REFERENCE_LYRICS: &str = "reference-lyrics.txt";

/// 文件指纹：大小 + 修改时间（毫秒），用于判断同一输入是否变化。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStamp {
    pub path: String,
    pub size: u64,
    pub mtime_ms: u128,
}

impl FileStamp {
    pub fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        let mtime_ms = meta
            .modified()
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_millis();
        Some(Self {
            path: path.to_string_lossy().into_owned(),
            size: meta.len(),
            mtime_ms,
        })
    }

    /// 同一文件内容未变的近似判定：非空且大小、修改时间完全相同。
    pub fn same_content(&self, other: &Self) -> bool {
        self.size > 0 && self.size == other.size && self.mtime_ms == other.mtime_ms
    }
}

/// 两个音频源是否同一首：指向同一文件（canonical 路径一致），或大小与修改时间一致。
pub fn same_source(a: &Path, b: &Path) -> bool {
    if let (Ok(ca), Ok(cb)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        if ca == cb {
            return true;
        }
    } else if a == b {
        return true;
    }
    match (FileStamp::of(a), FileStamp::of(b)) {
        (Some(sa), Some(sb)) => sa.same_content(&sb),
        _ => false,
    }
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> AppResult<()> {
    let json = serde_json::to_string_pretty(value)
        .map_err(|e| crate::error::AppError::Validation(format!("序列化复用指纹失败: {e}")))?;
    std::fs::write(path, json)?;
    Ok(())
}

fn input_wav(work_dir: &Path) -> PathBuf {
    work_dir.join(INPUT_WAV)
}

/// 解码产物可复用：`work/input.wav` 存在且记录的源指纹与当前源文件一致。
pub fn input_ready(source: &Path, work_dir: &Path) -> bool {
    if FileStamp::of(&input_wav(work_dir)).is_none() {
        return false;
    }
    let Some(current) = FileStamp::of(source) else {
        return false;
    };
    let Some(recorded) = read_json::<FileStamp>(&work_dir.join(INPUT_META)) else {
        return false;
    };
    recorded.same_content(&current)
}

/// 解码成功后记录源指纹。
pub fn mark_input_ready(source: &Path, work_dir: &Path) -> AppResult<()> {
    let stamp = FileStamp::of(source)
        .ok_or_else(|| crate::error::AppError::Validation(format!("源文件不可读: {}", source.display())))?;
    write_json(&work_dir.join(INPUT_META), &stamp)
}

/// 分离产物可复用：两条 stem 都非空，且 `split.meta.json` 记录的输入指纹与当前 `input.wav` 一致。
pub fn stems_ready(work_dir: &Path, stems_dir: &Path) -> bool {
    let non_empty = |name: &str| {
        std::fs::metadata(stems_dir.join(name))
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false)
    };
    if !non_empty("vocals.wav") || !non_empty("instrumental.wav") {
        return false;
    }
    let Some(current) = FileStamp::of(&input_wav(work_dir)) else {
        return false;
    };
    let Some(recorded) = read_json::<FileStamp>(&stems_dir.join(SPLIT_META)) else {
        return false;
    };
    recorded.same_content(&current)
}

/// 分离成功后记录输入指纹。
pub fn mark_stems_ready(work_dir: &Path, stems_dir: &Path) -> AppResult<()> {
    let stamp = FileStamp::of(&input_wav(work_dir))
        .ok_or_else(|| crate::error::AppError::Validation("缺少 input.wav 无法记录分离指纹".into()))?;
    write_json(&stems_dir.join(SPLIT_META), &stamp)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TranscribeMeta {
    model: String,
    wav: FileStamp,
    reference: Option<FileStamp>,
}

fn reference_stamp(work_dir: &Path) -> Option<FileStamp> {
    FileStamp::of(&work_dir.join(REFERENCE_LYRICS))
}

/// 既有时间轴可复用：记录的模型一致、`input.wav` 未变、`timeline.json` 可读。
/// 仅比较模型与输入；参考歌词是否变化由 `reference_changed` 单独判断。
pub fn reusable_timeline(wav: &Path, work_dir: &Path, model: &str) -> Option<Timeline> {
    let meta = read_json::<TranscribeMeta>(&work_dir.join(TRANSCRIBE_META))?;
    if meta.model != model {
        return None;
    }
    let current = FileStamp::of(wav)?;
    if !meta.wav.same_content(&current) {
        return None;
    }
    read_json::<Timeline>(&work_dir.join(TIMELINE))
}

/// 参考歌词自上次转录记录以来是否发生变化（新增、删除或修改）。
pub fn reference_changed(work_dir: &Path) -> bool {
    let recorded = read_json::<TranscribeMeta>(&work_dir.join(TRANSCRIBE_META))
        .and_then(|m| m.reference);
    match (recorded, reference_stamp(work_dir)) {
        (Some(a), Some(b)) => !a.same_content(&b),
        (None, None) => false,
        _ => true,
    }
}

/// 转录（或参考歌词重对齐）完成后写回 `timeline.json` 与指纹。
pub fn mark_transcribed(wav: &Path, work_dir: &Path, model: &str) -> AppResult<()> {
    let stamp = FileStamp::of(wav)
        .ok_or_else(|| crate::error::AppError::Validation("缺少 input.wav 无法记录转录指纹".into()))?;
    let meta = TranscribeMeta {
        model: model.to_string(),
        wav: stamp,
        reference: reference_stamp(work_dir),
    };
    write_json(&work_dir.join(TRANSCRIBE_META), &meta)
}

/// 已编码的导唱轨可复用：文件非空且不早于 `vocals.wav`。
pub fn vocal_m4a_fresh(vocal_m4a: &Path, vocals_wav: &Path) -> bool {
    let (Ok(out), Ok(src)) = (std::fs::metadata(vocal_m4a), std::fs::metadata(vocals_wav)) else {
        return false;
    };
    if !out.is_file() || out.len() == 0 {
        return false;
    }
    match (out.modified(), src.modified()) {
        (Ok(a), Ok(b)) => a >= b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn same_source_matches_identical_paths_and_identical_files() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("a.mp3");
        let b = tmp.path().join("b.mp3");
        write_file(&a, b"audio-bytes");
        write_file(&b, b"audio-bytes");
        // 不同路径、相同内容但 mtime 不同 → 不视为同一首
        let mtime = std::fs::metadata(&a).unwrap().modified().unwrap();
        std::fs::File::options()
            .write(true)
            .open(&b)
            .unwrap()
            .set_modified(mtime - std::time::Duration::from_secs(10))
            .unwrap();
        assert!(!same_source(&a, &b));
        std::fs::File::options()
            .write(true)
            .open(&b)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
        assert!(same_source(&a, &b), "大小与 mtime 一致应视为同源");
        // 同一路径的不同写法经 canonicalize 视为同源
        let dotted = tmp.path().join(".").join("a.mp3");
        assert!(same_source(&a, &dotted));
        // 不存在的相同字面路径也算同源（测试/离线场景）
        assert!(same_source(Path::new("/songs/demo.mp3"), Path::new("/songs/demo.mp3")));
        assert!(!same_source(Path::new("/songs/a.mp3"), Path::new("/songs/b.mp3")));
    }

    #[test]
    fn input_ready_requires_matching_source_stamp() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("song.mp3");
        let work = tmp.path().join("work");
        write_file(&source, b"audio");
        std::fs::create_dir_all(&work).unwrap();
        assert!(!input_ready(&source, &work));

        write_file(&input_wav(&work), b"wav");
        assert!(!input_ready(&source, &work), "无指纹不应复用");
        mark_input_ready(&source, &work).unwrap();
        assert!(input_ready(&source, &work));

        // 源文件被修改（mtime/size 变化）后不再复用
        write_file(&source, b"audio-changed");
        assert!(!input_ready(&source, &work));
    }

    #[test]
    fn stems_ready_requires_both_stems_and_matching_input() {
        let tmp = tempfile::tempdir().unwrap();
        let work = tmp.path().join("work");
        let stems = tmp.path().join("stems");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&stems).unwrap();
        write_file(&input_wav(&work), b"wav");
        write_file(&stems.join("vocals.wav"), b"v");
        write_file(&stems.join("instrumental.wav"), b"i");
        assert!(!stems_ready(&work, &stems), "无分离指纹不应复用");

        mark_stems_ready(&work, &stems).unwrap();
        assert!(stems_ready(&work, &stems));
        std::fs::remove_file(stems.join("instrumental.wav")).unwrap();
        assert!(!stems_ready(&work, &stems), "缺少伴奏不应复用");
    }

    #[test]
    fn reusable_timeline_requires_same_model_and_wav() {
        use crate::domain::timeline::Timeline;

        let tmp = tempfile::tempdir().unwrap();
        let work = tmp.path().join("work");
        let wav = work.join("input.wav");
        write_file(&wav, b"wav");
        let timeline = Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 10_000,
            offset_ms: 0,
            lines: vec![],
        };
        write_json(&work.join(TIMELINE), &timeline).unwrap();
        assert!(reusable_timeline(&wav, &work, "medium").is_none(), "无指纹不应复用");

        mark_transcribed(&wav, &work, "medium").unwrap();
        let loaded = reusable_timeline(&wav, &work, "medium").expect("同模型应复用");
        assert_eq!(loaded.duration_ms, 10_000);
        assert!(reusable_timeline(&wav, &work, "small").is_none(), "换模型不应复用");

        // 输入 WAV 变化后不复用
        std::thread::sleep(std::time::Duration::from_millis(5));
        write_file(&wav, b"wav-new-length");
        assert!(reusable_timeline(&wav, &work, "medium").is_none());
    }

    #[test]
    fn reference_changed_detects_file_add_update_and_remove() {
        let tmp = tempfile::tempdir().unwrap();
        let work = tmp.path().join("work");
        let wav = work.join("input.wav");
        write_file(&wav, b"wav");
        mark_transcribed(&wav, &work, "medium").unwrap();
        assert!(!reference_changed(&work), "无参考歌词且未记录 → 未变化");

        let reference = work.join(REFERENCE_LYRICS);
        write_file(&reference, b"line one\n");
        assert!(reference_changed(&work), "新增参考歌词应视为变化");
        mark_transcribed(&wav, &work, "medium").unwrap();
        assert!(!reference_changed(&work), "记录后未再变化");

        std::thread::sleep(std::time::Duration::from_millis(5));
        write_file(&reference, b"line one\nline two\n");
        assert!(reference_changed(&work), "参考歌词更新应视为变化");
        mark_transcribed(&wav, &work, "medium").unwrap();
        std::fs::remove_file(&reference).unwrap();
        assert!(reference_changed(&work), "删除参考歌词应视为变化");
    }

    #[test]
    fn vocal_m4a_fresh_compares_against_vocals_mtime() {
        let tmp = tempfile::tempdir().unwrap();
        let vocals = tmp.path().join("vocals.wav");
        let m4a = tmp.path().join("vocal.m4a");
        write_file(&vocals, b"v");
        assert!(!vocal_m4a_fresh(&m4a, &vocals));

        write_file(&m4a, b"encoded");
        assert!(vocal_m4a_fresh(&m4a, &vocals));

        // 新的 vocals 晚于旧 m4a → 需要重新编码
        let later = std::fs::metadata(&vocals).unwrap().modified().unwrap()
            + std::time::Duration::from_secs(30);
        std::fs::File::options()
            .write(true)
            .open(&vocals)
            .unwrap()
            .set_modified(later)
            .unwrap();
        assert!(!vocal_m4a_fresh(&m4a, &vocals));
    }
}
