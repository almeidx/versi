use std::collections::HashMap;
use std::sync::Arc;

use chrono::NaiveDate;
use versi_backend::{DetectedBackend, NodeVersion, RemoteVersion, VersionManager};
use versi_core::auto_update::UpdateProgress;
use versi_core::{
    AppUpdate, BackendUpdate, CachedPreparedAdvisory, ReleaseSchedule, SecurityAdvisory,
    VersionMeta,
};

use crate::backend_kind::BackendKind;
use crate::cache::CacheSnapshot;
use crate::error::AppError;
use crate::plan;
use crate::version_query;

use super::{
    ContextMenu, EnvironmentState, FetchState, MenuTarget, Notice, Operation, OperationQueue,
    Overlay, Page, RefreshSpinner, Selection, ShellSetupState,
};

pub struct MainState {
    pub backend_kind: BackendKind,
    pub backend: Arc<dyn VersionManager>,
    /// The version of the backend tool itself.
    pub backend_version: Option<String>,
    pub detected_backends: Vec<BackendKind>,
    /// The date that "end-of-life" and the other release phases are judged against.
    pub today: NaiveDate,
    pub env: EnvironmentState,
    pub available_versions: VersionCache,
    /// Installed majors that have a newer release, newest major first.
    pub updates: Vec<Update>,
    /// Installed versions that are end-of-life or match a security advisory.
    pub security_findings: HashMap<NodeVersion, VersionSecurityFinding>,
    pub operation_queue: OperationQueue,
    pub notices: Vec<Notice>,
    next_notice_id: usize,
    pub overlay: Option<Overlay>,
    pub search_query: String,
    pub lts_only: bool,
    pub hide_installed: bool,
    pub app_update: Option<AppUpdate>,
    pub app_update_state: AppUpdateState,
    pub app_update_check: FetchState,
    pub backend_update: Option<BackendUpdate>,
    pub backend_update_check: FetchState,
    pub page: Page,
    pub shells: ShellSetupState,
    pub log_file_size: Option<u64>,
    pub selection: Selection,
    pub refresh_spinner: RefreshSpinner,
    pub cursor_position: iced::Point,
}

/// The newest installed version of a major and the newer release that replaces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Update {
    pub from: NodeVersion,
    pub to: NodeVersion,
}

#[derive(Debug, Clone, Default)]
pub enum AppUpdateState {
    #[default]
    Idle,
    InProgress(UpdateProgress),
    RestartRequired,
    Failed(AppError),
}

impl AppUpdateState {
    /// Whether an update may be started: none is running or waiting for a restart.
    pub fn can_start(&self) -> bool {
        matches!(self, Self::Idle | Self::Failed(_))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionSecurityFinding {
    pub advisory_ids: Vec<String>,
    pub is_eol: bool,
}

impl std::fmt::Debug for MainState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MainState")
            .field("backend_kind", &self.backend_kind)
            .field("env", &self.env)
            .field("operation_queue", &self.operation_queue)
            .field("overlay", &self.overlay)
            .field("search_query", &self.search_query)
            .field("page", &self.page)
            .field("selection", &self.selection)
            .finish_non_exhaustive()
    }
}

impl MainState {
    pub fn new(
        backend_kind: BackendKind,
        backend: DetectedBackend,
        detected_backends: Vec<BackendKind>,
        today: NaiveDate,
    ) -> Self {
        let operation_queue = OperationQueue::new(backend.manager.single_version());
        Self {
            backend_kind,
            backend: backend.manager,
            backend_version: backend.version,
            detected_backends,
            today,
            env: EnvironmentState::default(),
            available_versions: VersionCache::default(),
            updates: Vec::new(),
            security_findings: HashMap::new(),
            operation_queue,
            notices: Vec::new(),
            next_notice_id: 0,
            overlay: None,
            search_query: String::new(),
            lts_only: false,
            hide_installed: false,
            app_update: None,
            app_update_state: AppUpdateState::default(),
            app_update_check: FetchState::default(),
            backend_update: None,
            backend_update_check: FetchState::default(),
            page: Page::default(),
            shells: ShellSetupState::default(),
            log_file_size: None,
            selection: Selection::default(),
            refresh_spinner: RefreshSpinner::default(),
            cursor_position: iced::Point::ORIGIN,
        }
    }

    /// Opens a context menu at the cursor, unless a dialog is open: a right-click made just
    /// before the dialog appeared can arrive after it.
    pub fn open_menu(&mut self, target: MenuTarget) {
        if !matches!(self.overlay, Some(Overlay::Dialog(_))) {
            self.overlay = Some(Overlay::Menu(ContextMenu {
                target,
                position: self.cursor_position,
            }));
        }
    }

    /// Closes the context menu, but leaves a dialog open.
    pub fn close_menu(&mut self) {
        if matches!(self.overlay, Some(Overlay::Menu(_))) {
            self.overlay = None;
        }
    }

    /// Reports a failed operation in the strip above the status bar.
    pub fn report_error(&mut self, message: String) {
        let id = self.next_notice_id;
        self.next_notice_id = self.next_notice_id.wrapping_add(1);
        self.notices.push(Notice::new(id, message));
    }

    /// Whether the app may start over with another backend. That drops this state, but not the
    /// operations already running, whose outcome would be taken for the other backend's.
    pub fn can_switch_backend(&self) -> bool {
        self.operation_queue.len() == 0
    }

    pub fn recompute_security_findings(&mut self) {
        let platform = CachedPreparedAdvisory::NATIVE_PLATFORM;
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
                let is_eol = schedule.is_some_and(|schedule| {
                    !schedule.is_active(installed.version.major, self.today)
                });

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

    pub fn update_for(&self, major: u32) -> Option<Update> {
        self.updates
            .iter()
            .copied()
            .find(|update| update.to.major == major)
    }

    /// Changing the query drops the selection, so the arrow keys start over in the new list.
    pub fn set_search_query(&mut self, query: String) {
        if self.search_query != query {
            self.search_query = query;
            self.selection.clear();
        }
    }

    /// The versions that are the default or may become it: those a failed set-default may have
    /// made it, the default the list shows, then what the running and queued set-defaults make
    /// it. The last set-default decides if it succeeds; if it fails, any earlier version may be
    /// the default. An update moves along the last version here, so the default the user sees
    /// comes after the unconfirmed ones.
    pub fn possible_defaults(&self) -> Vec<NodeVersion> {
        self.env
            .unconfirmed_defaults
            .iter()
            .copied()
            .chain(self.env.default_version)
            .chain(self.operation_queue.coming_defaults())
            .collect()
    }

    /// The steps that install `updates`, for the dialog that announces them and for running them.
    pub fn update_steps(&self, updates: &[Update], remove_old: bool) -> Vec<Operation> {
        plan::update_steps(
            &self.env.installed_versions,
            &self.possible_defaults(),
            updates,
            remove_old,
        )
    }

    /// The versions "Clean Up" removes, for the dialog that lists them and for removing them.
    pub fn cleanup(&self, older: bool, end_of_life: bool) -> Vec<NodeVersion> {
        plan::cleanup(
            &self.env.installed_versions,
            &self.possible_defaults(),
            self.available_versions.schedule.as_ref(),
            self.today,
            older,
            end_of_life,
        )
    }

    /// Whether the list shows search results instead of the installed versions.
    pub fn is_searching(&self) -> bool {
        !self.search_query.trim().is_empty()
    }

    /// The selected version while the list shows it. One that a collapsed group or a filter
    /// hides, or that is gone, does not count until its row is back.
    pub fn selected_version(&self) -> Option<NodeVersion> {
        self.visible_versions()
            .into_iter()
            .find(|version| self.selection.is_on(*version))
    }

    /// The versions the list currently shows, top to bottom.
    pub fn visible_versions(&self) -> Vec<NodeVersion> {
        if self.is_searching() {
            self.search_results()
                .into_iter()
                .map(|remote| remote.version)
                .collect()
        } else if self.env.load.error().is_some() {
            // The error takes the place of the list.
            Vec::new()
        } else {
            self.env
                .groups()
                .filter(|group| self.env.is_expanded(group[0].version.major))
                .flatten()
                .map(|installed| installed.version)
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
}

/// The kinds of data fetched from the network, each with a request lifecycle of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteKind {
    /// Every Node.js release the backend can install.
    Versions,
    Schedule,
    Metadata,
    Advisories,
}

impl RemoteKind {
    pub const ALL: [Self; 4] = [
        Self::Versions,
        Self::Schedule,
        Self::Metadata,
        Self::Advisories,
    ];
}

#[derive(Debug, Clone)]
pub enum RemoteData {
    Versions(Vec<RemoteVersion>),
    Schedule(ReleaseSchedule),
    Metadata(HashMap<String, VersionMeta>),
    Advisories(HashMap<String, SecurityAdvisory>),
}

/// The remote data, with what is derived from it and the state of its requests.
#[derive(Debug, Default)]
pub struct VersionCache {
    pub versions: Arc<Vec<RemoteVersion>>,
    pub latest_by_major: HashMap<u32, NodeVersion>,
    pub schedule: Option<ReleaseSchedule>,
    /// Keyed by version, as [`VersionCache::meta`] looks it up.
    pub metadata: Option<Arc<HashMap<String, VersionMeta>>>,
    pub security_advisories: Option<Arc<HashMap<String, SecurityAdvisory>>>,
    pub prepared_advisories: Option<Vec<(String, CachedPreparedAdvisory)>>,
    fetches: [FetchState; RemoteKind::ALL.len()],
}

impl VersionCache {
    pub fn fetch(&self, kind: RemoteKind) -> &FetchState {
        &self.fetches[kind as usize]
    }

    pub fn fetch_mut(&mut self, kind: RemoteKind) -> &mut FetchState {
        &mut self.fetches[kind as usize]
    }

    pub fn store(&mut self, data: RemoteData) {
        match data {
            RemoteData::Versions(versions) => {
                self.latest_by_major.clear();
                for remote in &versions {
                    self.latest_by_major
                        .entry(remote.version.major)
                        .and_modify(|latest| *latest = (*latest).max(remote.version))
                        .or_insert(remote.version);
                }
                self.versions = Arc::new(versions);
            }
            RemoteData::Schedule(schedule) => self.schedule = Some(schedule),
            RemoteData::Metadata(metadata) => self.metadata = Some(Arc::new(metadata)),
            RemoteData::Advisories(advisories) => {
                self.prepared_advisories = Some(
                    advisories
                        .iter()
                        .map(|(id, advisory)| {
                            (id.clone(), CachedPreparedAdvisory::from_advisory(advisory))
                        })
                        .collect(),
                );
                self.security_advisories = Some(Arc::new(advisories));
            }
        }
    }

    /// Everything fetched so far, for saving.
    pub fn snapshot(&self) -> CacheSnapshot {
        CacheSnapshot {
            remote_versions: Arc::clone(&self.versions),
            release_schedule: self.schedule.clone(),
            version_metadata: self.metadata.clone(),
            security_advisories: self.security_advisories.clone(),
        }
    }

    /// Takes over saved data, to show until the fetches complete.
    pub fn restore(&mut self, snapshot: CacheSnapshot) {
        let data = [
            Some(RemoteData::Versions(Arc::unwrap_or_clone(
                snapshot.remote_versions,
            ))),
            snapshot.release_schedule.map(RemoteData::Schedule),
            snapshot
                .version_metadata
                .map(|metadata| RemoteData::Metadata(Arc::unwrap_or_clone(metadata))),
            snapshot
                .security_advisories
                .map(|advisories| RemoteData::Advisories(Arc::unwrap_or_clone(advisories))),
        ];
        for data in data.into_iter().flatten() {
            self.store(data);
        }
    }

    pub fn meta(&self, version: NodeVersion) -> Option<&VersionMeta> {
        self.metadata.as_ref()?.get(&version.to_string())
    }

    pub fn lts_codename(&self, version: NodeVersion) -> Option<&str> {
        self.versions
            .iter()
            .find(|remote| remote.version == version)?
            .lts_codename
            .as_deref()
    }

    pub fn network_status(&self) -> NetworkStatus {
        let versions = self.fetch(RemoteKind::Versions);
        if versions.is_loading() {
            NetworkStatus::Fetching
        } else if versions.error().is_none() {
            NetworkStatus::Online
        } else if self.versions.is_empty() {
            NetworkStatus::Offline
        } else {
            NetworkStatus::Stale
        }
    }
}

pub enum NetworkStatus {
    Online,
    Fetching,
    Offline,
    Stale,
}

#[cfg(test)]
mod tests {
    use iced::Task;
    use versi_backend::NodeVersion;

    use super::{NetworkStatus, RemoteData, RemoteKind, VersionCache};
    use crate::error::AppError;
    use crate::test_fixtures::{
        advisories, installed, main_state, remote, schedule_with_eol_major,
    };

    #[test]
    fn stored_versions_track_the_latest_release_per_major_and_their_lts_names() {
        let mut cache = VersionCache::default();
        cache.store(RemoteData::Versions(vec![
            remote("v22.1.0", None),
            remote("v22.11.0", Some("Jod")),
            remote("v20.18.0", Some("Iron")),
        ]));

        assert_eq!(cache.latest_by_major[&22], NodeVersion::new(22, 11, 0));
        assert_eq!(
            cache.lts_codename(NodeVersion::new(20, 18, 0)),
            Some("Iron")
        );
        assert_eq!(cache.lts_codename(NodeVersion::new(22, 1, 0)), None);
    }

    #[test]
    fn a_restored_snapshot_gives_back_what_was_stored() {
        let mut cache = VersionCache::default();
        cache.store(RemoteData::Versions(vec![remote("v22.11.0", Some("Jod"))]));
        cache.store(RemoteData::Schedule(schedule_with_eol_major(16)));
        cache.store(RemoteData::Advisories(advisories("22.x", "^22.5.0")));

        let mut restored = VersionCache::default();
        restored.restore(cache.snapshot());

        assert_eq!(restored.latest_by_major[&22], NodeVersion::new(22, 11, 0));
        assert!(restored.schedule.is_some());
        assert!(restored.metadata.is_none());
        assert_eq!(restored.prepared_advisories.map(|a| a.len()), Some(1));
    }

    #[test]
    fn network_status_distinguishes_no_data_from_stale_data() {
        let failed = || {
            Err::<(), _>(AppError::version_fetch_failed(
                "Remote versions",
                "offline".to_string(),
            ))
        };
        let mut cache = VersionCache::default();

        let _ = cache
            .fetch_mut(RemoteKind::Versions)
            .start(|_| Task::<()>::none());
        assert!(matches!(cache.network_status(), NetworkStatus::Fetching));
        cache.fetch_mut(RemoteKind::Versions).finish(1, failed());
        assert!(matches!(cache.network_status(), NetworkStatus::Offline));

        cache.store(RemoteData::Versions(vec![remote("v22.1.0", None)]));
        assert!(matches!(cache.network_status(), NetworkStatus::Stale));
    }

    #[test]
    fn visible_versions_follow_expanded_groups_or_filtered_search_results() {
        let mut state = main_state();
        state.env.update_versions(vec![
            installed("v22.3.0", true),
            installed("v20.1.0", false),
        ]);
        state.env.collapsed.insert(20);
        assert_eq!(state.visible_versions(), [NodeVersion::new(22, 3, 0)]);

        state.available_versions.store(RemoteData::Versions(vec![
            remote("v22.3.0", Some("Jod")),
            remote("v22.2.0", None),
            remote("v20.1.0", None),
        ]));
        state.search_query = "22".to_string();
        state.hide_installed = true;
        assert_eq!(state.visible_versions(), [NodeVersion::new(22, 2, 0)]);

        state.lts_only = true;
        assert_eq!(state.visible_versions(), []);
    }
}
