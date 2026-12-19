use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub duration_ms: u64,
    pub timeline: String,
    pub entries: Vec<ManifestEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ManifestEntry {
    pub path: String,
    pub role: String,
    pub compression: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub optional: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_defaults_to_false() {
        let json = r#"{
            "format": "karaoke-pack",
            "version": 1,
            "id": "abc123",
            "title": "青藏高原",
            "artist": "歌手",
            "durationMs": 234560,
            "timeline": "timeline.json",
            "entries": [{
                "path": "instrumental.wav",
                "role": "instrumental",
                "compression": "store",
                "size": 41234567,
                "sha256": "deadbeef"
            }]
        }"#;

        let manifest: Manifest =
            serde_json::from_str(json).expect("deserialize manifest without optional");
        assert!(!manifest.entries[0].optional);
        assert_eq!(manifest.format, "karaoke-pack");
    }
}
