use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;
use versi_backend::{
    BackendDetection, BackendUpdate, InstallProgress, NodeVersion, RemoteVersion, VersionManager,
};
use versi_core::{
    AppUpdate, CachedPreparedAdvisory, ReleaseSchedule, SecurityAdvisory, VersionMeta,
};

use crate::backend_kind::BackendKind;
use crate::error::AppError;
use crate::version_query;

use super::{
    Batch, ContextMenu, EnvironmentState, Modal, OperationQueue, Page, SettingsModalState, Toast,
};

pub struct MainState {
    pub env: EnvironmentState,
    pub available_versions: VersionCache,
    pub operation_queue: OperationQueue,
    pub batch: Option<Batch>,
    pub install_progress: HashMap<NodeVersion, InstallProgress>,
    pub toasts: Vec<Toast>,
    next_toast_id: usize,
    pub modal: Option<Modal>,
    pub search_query: String,
    pub lts_only: bool,
    pub hide_installed: bool,
    pub backend: Arc<dyn VersionManager>,
    pub app_update: Option<AppUpdate>,
    pub app_update_state: AppUpdateState,
    pub app_update_check_in_flight: bool,
    pub app_update_last_checked_at: Option<Instant>,
    pub backend_update: Option<BackendUpdate>,
    pub page: Page,
    pub settings_state: SettingsModalState,
    /// The version keyboard actions and the row highlight apply to.
    pub selected: Option<NodeVersion>,
    /// When `selected` was last clicked; a second click soon after opens its details.
    pub selected_at: Option<Instant>,
    pub backend_name: BackendKind,
    pub backend_detection: BackendDetection,
    pub detected_backends: Vec<BackendKind>,
    pub refresh_rotation: f32,
    /// Installed versions that are end-of-life or match a security advisory.
    pub security_findings: HashMap<NodeVersion, VersionSecurityFinding>,
    pub context_menu: Option<ContextMenu>,
    pub cursor_position: iced::Point,
}

#[derive(Debug, Clone, Default)]
pub enum AppUpdateState {
    #[default]
    Idle,
    Downloading {
        downloaded: u64,
        total: u64,
    },
    Extracting,
    Applying,
    RestartRequired,
    Failed(AppError),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionSecurityFinding {
    pub advisory_ids: Vec<String>,
    pub is_eol: bool,
}

impl std::fmt::Debug for MainState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MainState")
            .field("env", &self.env)
            .field("operation_queue", &self.operation_queue)
            .field("modal", &self.modal)
            .field("search_query", &self.search_query)
            .field("backend", &self.backend.name())
            .field("page", &self.page)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl MainState {
    pub fn new(
        backend: Arc<dyn VersionManager>,
        backend_name: BackendKind,
        backend_detection: BackendDetection,
    ) -> Self {
        Self {
            env: EnvironmentState::new(),
            available_versions: VersionCache::default(),
            operation_queue: OperationQueue::new(),
            batch: None,
            install_progress: HashMap::new(),
            toasts: Vec::new(),
            next_toast_id: 0,
            modal: None,
            search_query: String::new(),
            lts_only: false,
            hide_installed: false,
            backend,
            app_update: None,
            app_update_state: AppUpdateState::default(),
            app_update_check_in_flight: false,
            app_update_last_checked_at: None,
            backend_update: None,
            page: Page::default(),
            settings_state: SettingsModalState::default(),
            selected: None,
            selected_at: None,
            backend_name,
            backend_detection,
            detected_backends: Vec::new(),
            refresh_rotation: 0.0,
            security_findings: HashMap::new(),
            context_menu: None,
            cursor_position: iced::Point::ORIGIN,
        }
    }

    /// Reports a failed operation in the strip above the status bar.
    pub fn report_error(&mut self, message: String) {
        let id = self.next_toast_id;
        self.next_toast_id = self.next_toast_id.wrapping_add(1);
        self.toasts.push(Toast::error(id, message));
    }

    pub fn remove_toast(&mut self, id: usize) {
        self.toasts.retain(|t| t.id != id);
    }

    /// Call after installed versions, the schedule or the advisories change.
    pub fn recompute_security_findings(&mut self) {
        let platform = native_platform();
        let prepared = self.available_versions.prepared_advisories.as_ref();
        let schedule = self.available_versions.schedule.as_ref();

        self.security_findings = self
            .env
            .installed_versions
            .iter()
            .filter_map(|installed| {
                let label = installed.version.to_string();
                let mut advisory_ids: Vec<String> = prepared
                    .into_iter()
                    .flatten()
                    .filter(|(_, advisory)| advisory.affects_version_on_platform(&label, platform))
                    .map(|(id, _)| id.clone())
                    .collect();
                advisory_ids.sort_unstable();
                let is_eol = schedule.is_some_and(|s| !s.is_active(installed.version.major));

                (is_eol || !advisory_ids.is_empty()).then_some((
                    installed.version,
                    VersionSecurityFinding {
                        advisory_ids,
                        is_eol,
                    },
                ))
            })
            .collect();
    }

    /// The versions the list currently shows, top to bottom.
    pub fn visible_versions(&self) -> Vec<NodeVersion> {
        if self.search_query.trim().is_empty() {
            self.env
                .version_groups
                .iter()
                .filter(|group| group.is_expanded)
                .flat_map(|group| group.versions.iter().map(|installed| installed.version))
                .collect()
        } else {
            self.search_results()
                .into_iter()
                .map(|remote| remote.version)
                .collect()
        }
    }

    pub fn search_results(&self) -> Vec<&RemoteVersion> {
        version_query::search(&self.available_versions.versions, &self.search_query)
            .into_iter()
            .filter(|remote| !self.lts_only || remote.lts_codename.is_some())
            .filter(|remote| {
                !self.hide_installed || !self.env.installed_set.contains(&remote.version)
            })
            .collect()
    }

    pub fn should_check_for_app_updates(&self, interval: Duration) -> bool {
        if self.app_update_check_in_flight {
            return false;
        }
        self.app_update_last_checked_at
            .is_none_or(|last_checked_at| {
                Instant::now().saturating_duration_since(last_checked_at) >= interval
            })
    }

    pub fn should_check_for_security_advisories(&self, interval: Duration) -> bool {
        if self
            .available_versions
            .security_fetch
            .cancel_token
            .is_some()
        {
            return false;
        }

        self.available_versions
            .security_last_checked_at
            .is_none_or(|last_checked_at| {
                Instant::now().saturating_duration_since(last_checked_at) >= interval
            })
    }
}

/// Tracks the request lifecycle for a cancellable async fetch.
#[derive(Debug, Default)]
pub struct FetchState {
    pub request_seq: u64,
    pub cancel_token: Option<CancellationToken>,
    pub error: Option<AppError>,
}

impl FetchState {
    /// Cancel any in-flight request and start a new one.
    /// Returns `(cancel_token, request_seq)` for the new request.
    pub fn start(&mut self) -> (CancellationToken, u64) {
        if let Some(token) = self.cancel_token.take() {
            token.cancel();
        }
        self.request_seq = self.request_seq.wrapping_add(1);
        let token = CancellationToken::new();
        self.cancel_token = Some(token.clone());
        (token, self.request_seq)
    }

    /// Check whether a response is still current. If so, clear the cancel
    /// token and return `true`; otherwise return `false` (stale).
    pub fn accept(&mut self, request_seq: u64) -> bool {
        if request_seq != self.request_seq {
            return false;
        }
        self.cancel_token = None;
        true
    }
}

#[derive(Debug, Default)]
pub struct VersionCache {
    pub versions: Arc<Vec<RemoteVersion>>,
    pub latest_by_major: HashMap<u32, NodeVersion>,
    pub lts_by_version: HashMap<NodeVersion, String>,
    pub loading: bool,
    pub remote: FetchState,
    pub schedule: Option<ReleaseSchedule>,
    pub schedule_fetch: FetchState,
    pub metadata: Option<Arc<HashMap<String, VersionMeta>>>,
    pub metadata_fetch: FetchState,
    pub security_advisories: Option<Arc<HashMap<String, SecurityAdvisory>>>,
    pub prepared_advisories: Option<Vec<(String, CachedPreparedAdvisory)>>,
    pub security_fetch: FetchState,
    pub security_last_checked_at: Option<Instant>,
}

impl VersionCache {
    pub fn set_versions(&mut self, versions: Vec<RemoteVersion>) {
        self.versions = Arc::new(versions);
        self.recompute_latest_by_major();
        self.recompute_lts_by_version();
    }

    fn recompute_latest_by_major(&mut self) {
        self.latest_by_major.clear();
        self.latest_by_major.reserve(self.versions.len().min(32));
        for version in self.versions.iter() {
            self.latest_by_major
                .entry(version.version.major)
                .and_modify(|existing| {
                    if version.version > *existing {
                        *existing = version.version;
                    }
                })
                .or_insert_with(|| version.version);
        }
    }

    fn recompute_lts_by_version(&mut self) {
        self.lts_by_version.clear();
        for version in self.versions.iter() {
            if let Some(codename) = &version.lts_codename {
                self.lts_by_version
                    .insert(version.version, codename.clone());
            }
        }
    }

    pub fn set_security_advisories(&mut self, advisories: Arc<HashMap<String, SecurityAdvisory>>) {
        let prepared = advisories
            .iter()
            .map(|(id, adv)| (id.clone(), CachedPreparedAdvisory::from_advisory(adv)))
            .collect();
        self.security_advisories = Some(advisories);
        self.prepared_advisories = Some(prepared);
    }

    pub fn network_status(&self) -> NetworkStatus {
        if self.loading {
            return NetworkStatus::Fetching;
        }
        if self.remote.error.is_some() {
            if self.versions.is_empty() {
                return NetworkStatus::Offline;
            }
            return NetworkStatus::Stale;
        }
        NetworkStatus::Online
    }
}

pub enum NetworkStatus {
    Online,
    Fetching,
    Offline,
    Stale,
}

fn native_platform() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "win32"
    }
    #[cfg(target_os = "macos")]
    {
        "darwin"
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        "linux"
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Arc;

    use versi_backend::NodeVersion;
    use versi_core::SecurityAdvisory;

    use super::{MainState, NetworkStatus, VersionCache};
    use crate::backend_kind::BackendKind;
    use crate::test_fixtures::{installed, remote, schedule_with_eol_major};

    fn main_state() -> MainState {
        let detection = versi_backend::BackendDetection {
            path: Some(PathBuf::from("fnm")),
            version: None,
            data_dir: None,
        };
        let backend =
            versi_backend::BackendProvider::create_manager(&versi_fnm::FnmProvider, &detection);
        MainState::new(backend, BackendKind::Fnm, detection)
    }

    #[test]
    fn set_versions_tracks_latest_release_and_lts_names_per_major() {
        let mut cache = VersionCache::default();
        cache.set_versions(vec![
            remote("v22.1.0", None),
            remote("v22.11.0", Some("Jod")),
            remote("v20.18.0", Some("Iron")),
        ]);

        assert_eq!(cache.latest_by_major[&22], NodeVersion::new(22, 11, 0));
        assert_eq!(cache.lts_by_version[&NodeVersion::new(20, 18, 0)], "Iron");
        assert!(
            !cache
                .lts_by_version
                .contains_key(&NodeVersion::new(22, 1, 0))
        );
    }

    #[test]
    fn network_status_distinguishes_no_data_from_stale_data() {
        let mut cache = VersionCache::default();
        cache.remote.error = Some(crate::error::AppError::version_fetch_failed(
            "Remote versions",
            "offline",
        ));
        assert!(matches!(cache.network_status(), NetworkStatus::Offline));

        cache.set_versions(vec![remote("v22.1.0", None)]);
        assert!(matches!(cache.network_status(), NetworkStatus::Stale));

        cache.loading = true;
        assert!(matches!(cache.network_status(), NetworkStatus::Fetching));
    }

    #[test]
    fn security_findings_cover_end_of_life_and_advisory_matches() {
        let mut state = main_state();
        state.env.update_versions(vec![
            installed("v22.3.0", true),
            installed("v22.9.0", false),
            installed("v16.20.0", false),
        ]);
        state.available_versions.schedule = Some(schedule_with_eol_major(16));
        state
            .available_versions
            .set_security_advisories(Arc::new(HashMap::from([(
                "163".to_string(),
                SecurityAdvisory {
                    cve: vec!["CVE-2099-0001".to_string()],
                    vulnerable: "22.x".to_string(),
                    patched: "^22.5.0".to_string(),
                    severity: String::new(),
                    reference: String::new(),
                    description: String::new(),
                    overview: String::new(),
                    affected_environments: vec!["all".to_string()],
                },
            )])));

        state.recompute_security_findings();

        let findings = &state.security_findings;
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[&NodeVersion::new(22, 3, 0)].advisory_ids, ["163"]);
        assert!(findings[&NodeVersion::new(16, 20, 0)].is_eol);
    }

    #[test]
    fn visible_versions_follow_expanded_groups_or_filtered_search_results() {
        let mut state = main_state();
        state.env.update_versions(vec![
            installed("v22.3.0", true),
            installed("v20.1.0", false),
        ]);
        state.env.version_groups[1].is_expanded = false;
        assert_eq!(state.visible_versions(), [NodeVersion::new(22, 3, 0)]);

        state.available_versions.set_versions(vec![
            remote("v22.3.0", Some("Jod")),
            remote("v22.2.0", None),
            remote("v20.1.0", None),
        ]);
        state.search_query = "22".to_string();
        state.hide_installed = true;
        assert_eq!(state.visible_versions(), [NodeVersion::new(22, 2, 0)]);

        state.lts_only = true;
        assert_eq!(state.visible_versions(), []);
    }
}
