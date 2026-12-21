//! 阶段 6 端到端冒烟：用本地 fake 替代真实分离/转录模型，
//! 走完 create → decode → split → transcribe → validate → package 的核心链。
//! Fake 在本文件内定义（源码里的 fake 是 #[cfg(test)] 内部类型，跨 crate 不可见），
//! 避免引入额外的 feature 机制。

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::Mutex;

use hound::{SampleFormat, WavSpec, WavWriter};
use sha2::{Digest, Sha256};
use zip::{CompressionMethod, ZipArchive};

use karaoke_packer_lib::commands::{create_project_in, AppState};
use karaoke_packer_lib::domain::job::Stage;
use karaoke_packer_lib::domain::manifest::Manifest;
use karaoke_packer_lib::domain::timeline::Timeline;
use karaoke_packer_lib::error::AppResult;
use karaoke_packer_lib::pipeline::decode::decode_to_wav;
use karaoke_packer_lib::pipeline::lyrics::{tokens_to_timeline, TranscriptToken};
use karaoke_packer_lib::pipeline::package::{write_package, PackageInput};
use karaoke_packer_lib::pipeline::split::{SplitResultDto, Splitter};
use karaoke_packer_lib::pipeline::transcribe::Transcriber;
use karaoke_packer_lib::validation::validate;

/// 写确定内容的 Float32 WAV，便于逐字节比对包内媒体。
fn write_wav(path: &Path, frames: u32, sample_rate: u32, channels: u16, value: f32) {
    let spec = WavSpec {
        channels,
        sample_rate,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut writer = WavWriter::create(path, spec).unwrap();
    for _ in 0..frames {
        for _ in 0..channels {
            writer.write_sample(value).unwrap();
        }
    }
    writer.finalize().unwrap();
}

struct FakeSplitter;

impl Splitter for FakeSplitter {
    fn split(&self, _wav: &Path, output_dir: &Path) -> AppResult<SplitResultDto> {
        std::fs::create_dir_all(output_dir)?;
        let vocals = output_dir.join("vocals.wav");
        let instrumental = output_dir.join("instrumental.wav");
        write_wav(&vocals, 1_000, 44_100, 2, 0.25);
        write_wav(&instrumental, 1_000, 44_100, 2, 0.75);
        Ok(SplitResultDto {
            vocals_path: vocals.to_string_lossy().into_owned(),
            instrumental_path: instrumental.to_string_lossy().into_owned(),
            duration_ms: 1_000,
        })
    }
}

struct FakeTranscriber;

impl Transcriber for FakeTranscriber {
    fn transcribe(&self, _wav: &Path, _model: &Path) -> AppResult<Vec<TranscriptToken>> {
        Ok(vec![
            TranscriptToken {
                text: "你好".into(),
                start_ms: 100,
                end_ms: 400,
            },
            TranscriptToken {
                text: "，".into(),
                start_ms: 400,
                end_ms: 450,
            },
            TranscriptToken {
                text: "世界".into(),
                start_ms: 500,
                end_ms: 900,
            },
        ])
    }
}

#[test]
fn e2e_smoke_create_decode_split_transcribe_validate_package() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();

    // 1. 真实 WAV fixture + 创建项目
    let source = base.join("song.wav");
    write_wav(&source, 44_100, 44_100, 2, 0.1);
    let state = AppState {
        projects: Mutex::new(HashMap::new()),
        base_dir: base.to_path_buf(),
    };
    let dto = create_project_in(&state, &source).unwrap();
    assert_eq!(dto.stage, Stage::Draft);
    let project = state
        .projects
        .lock()
        .unwrap()
        .get(&dto.id)
        .unwrap()
        .clone();

    // 2. 真实解码 → work/input.wav
    let input_wav = project.work_dir().join("input.wav");
    let meta = decode_to_wav(&source, &input_wav, 44_100, 2).unwrap();
    assert_eq!(meta.duration_ms, 1_000);
    assert_eq!((meta.sample_rate, meta.channels), (44_100, 2));

    // 3. fake 分离 → stems/
    let split = FakeSplitter.split(&input_wav, &project.stems_dir()).unwrap();
    assert_eq!(split.duration_ms, 1_000);
    let instrumental = project.stems_dir().join("instrumental.wav");
    let instrumental_bytes = std::fs::read(&instrumental).unwrap();

    // 4. fake 转录（按设计读取分离后的人声轨）→ 归一化时间轴
    let vocals = project.stems_dir().join("vocals.wav");
    let tokens = FakeTranscriber
        .transcribe(&vocals, Path::new("model.bin"))
        .unwrap();
    let timeline = tokens_to_timeline(tokens, meta.duration_ms);
    assert_eq!(timeline.lines.len(), 2);
    assert_eq!(timeline.lines[0].text, "你好，");
    assert_eq!(timeline.lines[1].text, "世界");

    // 5. 校验应无 ERROR（端到端产物可直接打包）
    let report = validate(&timeline, timeline.duration_ms);
    assert!(report.errors.is_empty(), "e2e 时间轴不应有 ERROR: {report:?}");
    assert!(report.warnings.is_empty(), "e2e 时间轴不应有 WARNING: {report:?}");

    // 6. 打包
    let input = PackageInput::new(
        timeline.clone(),
        instrumental.clone(),
        "端到端标题".into(),
        "歌手".into(),
        meta.duration_ms,
    );
    let out = project.work_dir().join("e2e.kpkg");
    let manifest = write_package(&input, &out).unwrap();
    assert!(out.is_file(), "包文件应存在");

    // 7. 打开 zip 逐项断言
    let mut archive = ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
    assert!(archive.by_name("timeline.json").is_ok());
    assert!(archive.by_name("manifest.json").is_ok());

    let packaged_instrumental = {
        let mut entry = archive.by_name("instrumental.wav").unwrap();
        assert_eq!(entry.compression(), CompressionMethod::Stored, "媒体应 store");
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        bytes
    };
    assert_eq!(
        packaged_instrumental, instrumental_bytes,
        "包内伴奏字节应与假分离输出完全一致"
    );
    let recorded = manifest
        .entries
        .iter()
        .find(|e| e.path == "instrumental.wav")
        .expect("manifest 应记录 instrumental");
    assert_eq!(recorded.size, packaged_instrumental.len() as u64);
    assert_eq!(
        recorded.sha256,
        hex::encode(Sha256::digest(&packaged_instrumental))
    );

    let restored: Timeline = {
        let mut entry = archive.by_name(&manifest.timeline).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    };
    assert_eq!(restored, timeline, "包内 timeline 应与生成的 timeline 一致");

    let restored_manifest: Manifest = {
        let mut entry = archive.by_name("manifest.json").unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    };
    assert_eq!(restored_manifest, manifest, "包内 manifest 应与返回值一致");
}
