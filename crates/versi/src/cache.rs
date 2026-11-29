//! The on-disk copy of the remote version data, shown until a fetch completes.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use versi_backend::RemoteVersion;
use versi_core::{ReleaseSchedule, SecurityAdvisory, VersionMeta};

use crate::fs_utils::{quarantine_invalid_file, write_atomic};

#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("cache file I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid cache file: {0}")]
    Json(#[from] serde_json::Error),
}

/// The remote data as the app holds it in memory, shared rather than copied, and as it is
/// written to disk.
#[derive(Debug, Serialize, Deserialize)]
pub struct CacheSnapshot {
    pub remote_versions: Arc<Vec<RemoteVersion>>,
    pub release_schedule: Option<ReleaseSchedule>,
    pub version_metadata: Option<Arc<HashMap<String, VersionMeta>>>,
    pub security_advisories: Option<Arc<HashMap<String, SecurityAdvisory>>>,
}

impl CacheSnapshot {
    /// Load the cache, or `None` when nothing was cached yet. A file that
    /// does not parse is moved aside so the next save starts clean.
    pub fn load(path: &Path) -> Result<Option<Self>, CacheError> {
        let data = match std::fs::read(path) {
            Ok(data) => data,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let cache = serde_json::from_slice(&data).inspect_err(|_| quarantine_invalid_file(path))?;
        Ok(Some(cache))
    }

    pub fn save(&self, path: &Path) -> Result<(), CacheError> {
        Ok(write_atomic(path, &serde_json::to_vec(self)?)?)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use versi_core::VersionMeta;

    use super::{CacheError, CacheSnapshot};
    use crate::test_fixtures::{advisories, remote, schedule_with_eol_major};

    fn file_names(dir: &std::path::Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .expect("read temp dir")
            .map(|entry| entry.expect("dir entry").file_name().into_string().unwrap())
            .collect()
    }

    #[test]
    fn saved_snapshot_replaces_the_previous_file_and_loads_back() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let path = dir.path().join("versions.json");
        std::fs::write(&path, "previous contents").expect("write previous cache");

        CacheSnapshot {
            remote_versions: Arc::new(vec![remote("v22.10.0", Some("Jod"))]),
            release_schedule: Some(schedule_with_eol_major(16)),
            version_metadata: Some(Arc::new(HashMap::from([(
                "v22.10.0".to_string(),
                VersionMeta {
                    date: "2025-11-01".to_string(),
                    security: false,
                    npm: Some("10.9.0".to_string()),
                    v8: None,
                    openssl: None,
                },
            )]))),
            security_advisories: Some(Arc::new(advisories("22.x", "^22.22.0"))),
        }
        .save(&path)
        .expect("save cache");

        let loaded = CacheSnapshot::load(&path)
            .expect("cache should parse")
            .expect("cache should exist");
        assert_eq!(loaded.remote_versions.len(), 1);
        assert_eq!(loaded.remote_versions[0].version.to_string(), "v22.10.0");
        assert_eq!(
            loaded.remote_versions[0].lts_codename.as_deref(),
            Some("Jod")
        );
        assert!(
            loaded
                .release_schedule
                .is_some_and(|schedule| schedule.versions.contains_key(&16))
        );
        assert_eq!(
            loaded.version_metadata.expect("metadata")["v22.10.0"]
                .npm
                .as_deref(),
            Some("10.9.0")
        );
        assert_eq!(
            loaded.security_advisories.expect("advisories")["163"].patched,
            "^22.22.0"
        );
        assert_eq!(file_names(dir.path()), ["versions.json"]);
    }

    #[test]
    fn corrupt_cache_is_reported_and_moved_aside() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let path = dir.path().join("versions.json");
        std::fs::write(&path, "{not-valid-json").expect("write corrupt cache");

        assert!(matches!(
            CacheSnapshot::load(&path),
            Err(CacheError::Json(_))
        ));

        let names = file_names(dir.path());
        assert_eq!(names.len(), 1);
        assert!(names[0].starts_with("versions.json.corrupt-"), "{names:?}");
        assert!(matches!(CacheSnapshot::load(&path), Ok(None)));
    }

    #[test]
    fn caches_with_missing_or_unknown_fields_still_load() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let path = dir.path().join("versions.json");
        std::fs::write(
            &path,
            r#"{
                "remote_versions": [
                    {"version": {"major": 20, "minor": 11, "patch": 0}, "lts_codename": "Iron", "is_latest": true}
                ],
                "release_schedule": null,
                "cached_at": "2026-02-20T12:00:00Z",
                "field_from_another_release": {"anything": 1}
            }"#,
        )
        .expect("write cache");

        let loaded = CacheSnapshot::load(&path)
            .expect("cache should parse")
            .expect("cache should exist");
        assert_eq!(loaded.remote_versions[0].version.to_string(), "v20.11.0");
        assert!(loaded.version_metadata.is_none());
        assert!(loaded.security_advisories.is_none());
    }
}
