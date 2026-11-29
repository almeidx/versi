//! The on-disk copy of the remote version data, shown until a fetch completes.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, LazyLock, mpsc};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use versi_backend::RemoteVersion;
use versi_core::{ReleaseSchedule, SecurityAdvisory, VersionMeta};
use versi_platform::AppPaths;

use crate::fs_utils::quarantine_invalid_file;

const SAVE_DEBOUNCE: Duration = Duration::from_millis(250);

#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("failed to resolve app paths: {0}")]
    Paths(#[from] versi_platform::AppPathsError),
    #[error("cache file I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid cache file: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Deserialize)]
pub struct DiskCache {
    pub remote_versions: Vec<RemoteVersion>,
    pub release_schedule: Option<ReleaseSchedule>,
    pub version_metadata: Option<HashMap<String, VersionMeta>>,
    pub security_advisories: Option<HashMap<String, SecurityAdvisory>>,
    pub cached_at: DateTime<Utc>,
}

impl DiskCache {
    /// Load the cache, or `None` when nothing was cached yet. A file that
    /// does not parse is moved aside so the next save starts clean.
    pub fn load() -> Result<Option<Self>, CacheError> {
        Self::load_from(&AppPaths::new()?.version_cache_file())
    }

    fn load_from(path: &Path) -> Result<Option<Self>, CacheError> {
        let data = match std::fs::read(path) {
            Ok(data) => data,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let cache = serde_json::from_slice(&data).inspect_err(|_| quarantine_invalid_file(path))?;
        Ok(Some(cache))
    }
}

/// The cached data as the app holds it in memory, shared rather than copied.
pub struct CacheSnapshot {
    pub remote_versions: Arc<Vec<RemoteVersion>>,
    pub release_schedule: Option<ReleaseSchedule>,
    pub version_metadata: Option<Arc<HashMap<String, VersionMeta>>>,
    pub security_advisories: Option<Arc<HashMap<String, SecurityAdvisory>>>,
}

impl CacheSnapshot {
    /// Write the snapshot from a background thread. Snapshots queued shortly
    /// after one another collapse into the newest.
    pub fn save_in_background(self) {
        static QUEUE: LazyLock<mpsc::Sender<CacheSnapshot>> = LazyLock::new(|| {
            let (sender, receiver) = mpsc::channel::<CacheSnapshot>();
            std::thread::spawn(move || {
                while let Ok(mut snapshot) = receiver.recv() {
                    while let Ok(newer) = receiver.recv_timeout(SAVE_DEBOUNCE) {
                        snapshot = newer;
                    }
                    if let Err(error) = snapshot.save() {
                        log::warn!("Failed to save version cache: {error}");
                    }
                }
            });
            sender
        });

        // Unit tests drive the fetch handlers and must not overwrite the user's cache.
        if !cfg!(test) {
            let _ = QUEUE.send(self);
        }
    }

    fn save(&self) -> Result<(), CacheError> {
        let paths = AppPaths::new()?;
        paths.ensure_dirs()?;
        self.save_to(&paths.version_cache_file())
    }

    fn save_to(&self, path: &Path) -> Result<(), CacheError> {
        #[derive(Serialize)]
        struct OnDisk<'a> {
            remote_versions: &'a [RemoteVersion],
            release_schedule: Option<&'a ReleaseSchedule>,
            version_metadata: Option<&'a HashMap<String, VersionMeta>>,
            security_advisories: Option<&'a HashMap<String, SecurityAdvisory>>,
            cached_at: DateTime<Utc>,
        }

        let data = serde_json::to_vec(&OnDisk {
            remote_versions: &self.remote_versions,
            release_schedule: self.release_schedule.as_ref(),
            version_metadata: self.version_metadata.as_deref(),
            security_advisories: self.security_advisories.as_deref(),
            cached_at: Utc::now(),
        })?;

        // Write beside the cache and rename over it, so a crash never leaves
        // a partial file. The handle is closed before the rename for Windows.
        let tmp_path = path.with_extension(format!("{}.tmp", std::process::id()));
        let written = std::fs::File::create(&tmp_path)
            .and_then(|mut file| {
                file.write_all(&data)?;
                file.sync_all()
            })
            .and_then(|()| std::fs::rename(&tmp_path, path));
        if written.is_err() {
            let _ = std::fs::remove_file(&tmp_path);
        }
        Ok(written?)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use versi_core::{SecurityAdvisory, VersionMeta};

    use super::{CacheError, CacheSnapshot, DiskCache};
    use crate::test_fixtures::{remote, schedule_with_eol_major};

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
            security_advisories: Some(Arc::new(HashMap::from([(
                "163".to_string(),
                SecurityAdvisory {
                    cve: vec!["CVE-2026-21637".to_string()],
                    vulnerable: "22.x".to_string(),
                    patched: "^22.22.0".to_string(),
                    severity: "medium".to_string(),
                    reference: String::new(),
                    description: String::new(),
                    overview: String::new(),
                    affected_environments: vec!["all".to_string()],
                },
            )]))),
        }
        .save_to(&path)
        .expect("save cache");

        let loaded = DiskCache::load_from(&path)
            .expect("cache should parse")
            .expect("cache should exist");
        assert_eq!(loaded.remote_versions.len(), 1);
        assert_eq!(loaded.remote_versions[0].version.to_string(), "v22.10.0");
        assert_eq!(
            loaded.remote_versions[0].lts_codename.as_deref(),
            Some("Jod")
        );
        assert!(loaded.release_schedule.is_some_and(|s| !s.is_active(16)));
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
            DiskCache::load_from(&path),
            Err(CacheError::Json(_))
        ));

        let names = file_names(dir.path());
        assert_eq!(names.len(), 1);
        assert!(names[0].starts_with("versions.json.corrupt-"), "{names:?}");
        assert!(matches!(DiskCache::load_from(&path), Ok(None)));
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

        let loaded = DiskCache::load_from(&path)
            .expect("cache should parse")
            .expect("cache should exist");
        assert_eq!(loaded.remote_versions[0].version.to_string(), "v20.11.0");
        assert!(loaded.version_metadata.is_none());
        assert!(loaded.security_advisories.is_none());
    }
}
