use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;
use zip::result::ZipError;
use zip::{CompressionMethod, ZipWriter};

use crate::domain::manifest::{Manifest, ManifestEntry};
use crate::domain::timeline::Timeline;
use crate::error::{AppError, AppResult};

#[derive(Clone, Debug)]
pub struct PackageInput {
    pub timeline: Timeline,
    pub timeline_name: String,
    pub instrumental_path: PathBuf,
    pub vocal_m4a: Option<PathBuf>,
    /// 封面路径 + 扩展名（如 `jpg`），包名固定为 `cover.<ext>`。
    pub cover: Option<(PathBuf, String)>,
    pub pitch: Option<PathBuf>,
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
}

impl PackageInput {
    /// 默认时间轴文件名为 `timeline.json`。
    pub fn new(
        timeline: Timeline,
        instrumental_path: PathBuf,
        title: String,
        artist: String,
        duration_ms: u64,
    ) -> Self {
        Self {
            timeline,
            timeline_name: "timeline.json".into(),
            instrumental_path,
            vocal_m4a: None,
            cover: None,
            pitch: None,
            title,
            artist,
            duration_ms,
        }
    }
}

fn zip_err(err: ZipError) -> AppError {
    AppError::Package(format!("zip 写入失败: {err}"))
}

fn compression_name(method: CompressionMethod) -> AppResult<&'static str> {
    match method {
        CompressionMethod::Deflated => Ok("deflate"),
        CompressionMethod::Stored => Ok("store"),
        other => Err(AppError::Package(format!(
            "不支持的压缩方法: {other:?}"
        ))),
    }
}

fn write_entry(
    zip: &mut ZipWriter<std::fs::File>,
    name: &str,
    role: &str,
    method: CompressionMethod,
    bytes: &[u8],
    optional: bool,
) -> AppResult<ManifestEntry> {
    let options = SimpleFileOptions::default().compression_method(method);
    zip.start_file(name, options).map_err(zip_err)?;
    zip.write_all(bytes)?;
    Ok(ManifestEntry {
        path: name.to_string(),
        role: role.to_string(),
        compression: compression_name(method)?.to_string(),
        size: bytes.len() as u64,
        sha256: hex::encode(Sha256::digest(bytes)),
        optional,
    })
}

/// 写出 `.kpkg`（标准 ZIP）：媒体 store，JSON deflate，manifest 最后写入。
pub fn write_package(input: &PackageInput, out: &Path) -> AppResult<Manifest> {
    let timeline_bytes = serde_json::to_vec(&input.timeline)
        .map_err(|e| AppError::Package(format!("序列化时间轴失败: {e}")))?;
    let timeline_hash = hex::encode(Sha256::digest(&timeline_bytes));

    let mut zip = ZipWriter::new(std::fs::File::create(out)?);
    // 时间轴本身不进 entries：manifest 的 timeline 字段指向其文件名，hash 用于 id。
    write_entry(
        &mut zip,
        &input.timeline_name,
        "timeline",
        CompressionMethod::Deflated,
        &timeline_bytes,
        false,
    )?;

    let mut entries = Vec::new();
    entries.push(write_entry(
        &mut zip,
        "instrumental.wav",
        "instrumental",
        CompressionMethod::Stored,
        &std::fs::read(&input.instrumental_path)?,
        false,
    )?);
    if let Some(path) = &input.vocal_m4a {
        entries.push(write_entry(
            &mut zip,
            "vocal.m4a",
            "guide_vocal",
            CompressionMethod::Stored,
            &std::fs::read(path)?,
            true,
        )?);
    }
    if let Some((path, extension)) = &input.cover {
        entries.push(write_entry(
            &mut zip,
            &format!("cover.{extension}"),
            "cover",
            CompressionMethod::Stored,
            &std::fs::read(path)?,
            true,
        )?);
    }
    if let Some(path) = &input.pitch {
        entries.push(write_entry(
            &mut zip,
            "pitch.json",
            "pitch",
            CompressionMethod::Deflated,
            &std::fs::read(path)?,
            true,
        )?);
    }

    let manifest = Manifest {
        format: "karaoke-pack".into(),
        version: 1,
        id: timeline_hash[..16].to_string(),
        title: input.title.clone(),
        artist: input.artist.clone(),
        duration_ms: input.duration_ms,
        timeline: input.timeline_name.clone(),
        entries,
    };
    let manifest_bytes = serde_json::to_vec(&manifest)
        .map_err(|e| AppError::Package(format!("序列化 manifest 失败: {e}")))?;
    write_entry(
        &mut zip,
        "manifest.json",
        "manifest",
        CompressionMethod::Deflated,
        &manifest_bytes,
        false,
    )?;
    zip.finish().map_err(zip_err)?;
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use sha2::{Digest, Sha256};
    use zip::{CompressionMethod, ZipArchive};

    use crate::domain::timeline::{LyricLine, LyricWord, Timeline};

    #[test]
    fn package_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let instrumental = dir.join("instrumental.wav");
        let vocal = dir.join("vocal.m4a");
        let cover = dir.join("art.jpg");
        let pitch = dir.join("pitch.json");
        std::fs::write(&instrumental, b"RIFF-instrumental-bytes").unwrap();
        std::fs::write(&vocal, b"m4a-bytes").unwrap();
        std::fs::write(&cover, b"jpeg-bytes").unwrap();
        std::fs::write(&pitch, b"{\"notes\":[]}").unwrap();

        let timeline = Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 10_000,
            offset_ms: 0,
            lines: vec![LyricLine {
                id: "l1".into(),
                start_ms: 1_000,
                end_ms: 3_000,
                text: "你好".into(),
                words: vec![LyricWord {
                    text: "你好".into(),
                    start_ms: 1_000,
                    end_ms: 3_000,
                    reviewed: true,
                }],
            }],
        };
        let input = crate::pipeline::package::PackageInput {
            timeline: timeline.clone(),
            timeline_name: "timeline.json".into(),
            instrumental_path: instrumental,
            vocal_m4a: Some(vocal),
            cover: Some((cover, "jpg".into())),
            pitch: Some(pitch),
            title: "歌".into(),
            artist: "歌手".into(),
            duration_ms: 10_000,
        };
        let out = dir.join("song.kpkg");

        let manifest = crate::pipeline::package::write_package(&input, &out).unwrap();

        let file = std::fs::File::open(&out).unwrap();
        let mut archive = ZipArchive::new(file).unwrap();
        let expected: Vec<(&str, CompressionMethod)> = vec![
            ("timeline.json", CompressionMethod::Deflated),
            ("instrumental.wav", CompressionMethod::Stored),
            ("vocal.m4a", CompressionMethod::Stored),
            ("cover.jpg", CompressionMethod::Stored),
            ("pitch.json", CompressionMethod::Deflated),
            ("manifest.json", CompressionMethod::Deflated),
        ];
        for (name, method) in &expected {
            let mut entry = archive.by_name(name).unwrap_or_else(|_| panic!("缺少条目 {name}"));
            assert_eq!(entry.compression(), *method, "{name} 压缩方法不符");
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            if *name == "manifest.json" {
                let restored: crate::domain::manifest::Manifest =
                    serde_json::from_slice(&bytes).unwrap();
                assert_eq!(restored, manifest);
            } else if *name == "timeline.json" {
                let restored: Timeline = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(restored, timeline);
            } else if let Some(recorded) = manifest.entries.iter().find(|e| e.path == *name) {
                assert_eq!(recorded.size, bytes.len() as u64, "{name} size 不符");
                assert_eq!(
                    recorded.sha256,
                    hex::encode(Sha256::digest(&bytes)),
                    "{name} sha256 不符"
                );
            } else {
                panic!("manifest 缺少条目 {name}");
            }
        }
        assert_eq!(archive.len(), expected.len() as usize);

        let mut timeline_entry = archive.by_name(&manifest.timeline).unwrap();
        let mut timeline_bytes = Vec::new();
        timeline_entry.read_to_end(&mut timeline_bytes).unwrap();
        let _: Timeline = serde_json::from_slice(&timeline_bytes).unwrap();

        let timeline_json = serde_json::to_vec(&timeline).unwrap();
        assert_eq!(
            manifest.id,
            hex::encode(Sha256::digest(&timeline_json))[..16]
        );
    }

    #[test]
    fn package_without_optionals_and_roles() {
        let tmp = tempfile::tempdir().unwrap();
        let instrumental = tmp.path().join("instrumental.wav");
        std::fs::write(&instrumental, b"wav").unwrap();
        let timeline = Timeline {
            version: 1,
            language: "zh".into(),
            duration_ms: 1_000,
            offset_ms: 0,
            lines: vec![],
        };
        let input = crate::pipeline::package::PackageInput::new(
            timeline,
            instrumental,
            "标题".into(),
            "歌手".into(),
            1_000,
        );
        let out = tmp.path().join("plain.kpkg");

        let manifest = crate::pipeline::package::write_package(&input, &out).unwrap();

        assert_eq!(manifest.entries.len(), 1);
        assert_eq!(manifest.entries[0].role, "instrumental");
        assert!(!manifest.entries[0].optional);
        assert_eq!(manifest.entries[0].compression, "store");
        let mut archive = ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        assert_eq!(archive.len(), 3);
        assert!(archive.by_name("timeline.json").is_ok());
        assert!(archive.by_name("manifest.json").is_ok());
        assert!(archive.by_name("vocal.m4a").is_err());
        assert!(archive.by_name("pitch.json").is_err());
    }
}
