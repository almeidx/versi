//! Remote data (the release list, release schedule, version metadata and
//! security advisories) and the app and backend update checks.

use std::time::Duration;

use iced::Task;
use versi_backend::VersionManager;
use versi_core::{
    AppUpdate, BackendUpdate, check_for_update, check_github_backend_update,
    fetch_release_schedule, fetch_security_advisories, fetch_version_metadata,
};

use crate::error::{AppError, AppErrorDetail};
use crate::message::Message;
use crate::settings::AppUpdateBehavior;
use crate::state::{AppState, RemoteData, RemoteKind};

use super::Versi;
use super::async_helpers::{FETCH_TIMEOUT, retry, run_with_timeout};

/// How long to wait before each further attempt at a remote fetch.
const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(15),
];

/// What a failed or timed-out fetch is called in its error.
fn resource(kind: RemoteKind) -> &'static str {
    match kind {
        RemoteKind::Versions => "Remote versions",
        RemoteKind::Schedule => "Release schedule",
        RemoteKind::Metadata => "Version metadata",
        RemoteKind::Advisories => "Security advisories",
    }
}

async fn fetch(
    kind: RemoteKind,
    backend: &dyn VersionManager,
    client: &reqwest::Client,
) -> Result<RemoteData, AppErrorDetail> {
    Ok(match kind {
        RemoteKind::Versions => RemoteData::Versions(backend.list_remote().await?),
        RemoteKind::Schedule => RemoteData::Schedule(fetch_release_schedule(client).await?),
        RemoteKind::Metadata => RemoteData::Metadata(fetch_version_metadata(client).await?),
        RemoteKind::Advisories => RemoteData::Advisories(fetch_security_advisories(client).await?),
    })
}

impl Versi {
    /// Fetch one kind of remote data, with retries, superseding a fetch of it in flight.
    pub(super) fn fetch_remote(&mut self, kind: RemoteKind) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let backend = state.backend.clone();
        let client = self.http_client.clone();
        let resource = resource(kind);

        state
            .available_versions
            .fetch_mut(kind)
            .start(|request_seq| {
                Task::perform(
                    async move {
                        retry(&RETRY_DELAYS, || {
                            run_with_timeout(
                                FETCH_TIMEOUT,
                                resource,
                                fetch(kind, backend.as_ref(), &client),
                                |error| AppError::version_fetch_failed(resource, error),
                            )
                        })
                        .await
                    },
                    move |result| Message::RemoteFetched {
                        kind,
                        request_seq,
                        result: Box::new(result),
                    },
                )
            })
    }

    pub(super) fn fetch_all_remote_data(&mut self) -> Task<Message> {
        Task::batch(RemoteKind::ALL.map(|kind| self.fetch_remote(kind)))
    }

    /// Store fetched data and queue all of it for saving, so the next start can show it at
    /// once.
    pub(super) fn handle_remote_fetched(
        &mut self,
        kind: RemoteKind,
        request_seq: u64,
        result: Result<RemoteData, AppError>,
    ) {
        let AppState::Main(state) = &mut self.state else {
            return;
        };
        let cache = &mut state.available_versions;
        let Some(data) = cache.fetch_mut(kind).finish(request_seq, result) else {
            return;
        };
        cache.store(data);
        self.cache_saver.save_later(cache.snapshot());
        self.refresh_derived();
    }

    /// Check for a newer Versi, unless a check is running or checks are turned off.
    pub(super) fn check_for_app_update(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        if self.settings.app_update_behavior == AppUpdateBehavior::DoNotCheck
            || state.app_update_check.is_loading()
        {
            return Task::none();
        }

        let client = self.http_client.clone();
        state.app_update_check.start(|request_seq| {
            Task::perform(
                async move {
                    run_with_timeout(
                        FETCH_TIMEOUT,
                        "Check for app update",
                        check_for_update(&client, env!("CARGO_PKG_VERSION")),
                        |error| AppError::update_check_failed("App", error),
                    )
                    .await
                },
                move |result| Message::AppUpdateChecked {
                    request_seq,
                    result: Box::new(result),
                },
            )
        })
    }

    pub(super) fn handle_app_update_checked(
        &mut self,
        request_seq: u64,
        result: Result<Option<AppUpdate>, AppError>,
    ) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let Some(update) = state.app_update_check.finish(request_seq, result) else {
            return Task::none();
        };
        state.app_update = update;

        if self.settings.app_update_behavior == AppUpdateBehavior::AutomaticallyUpdate {
            self.handle_start_app_update()
        } else {
            Task::none()
        }
    }

    pub(super) fn check_for_backend_update(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let Some(version) = state.backend_version.clone() else {
            return Task::none();
        };
        let repo = state.backend_kind.provider().release_repo();
        let client = self.http_client.clone();
        state.backend_update_check.start(|request_seq| {
            Task::perform(
                async move {
                    run_with_timeout(
                        FETCH_TIMEOUT,
                        "Check for backend update",
                        check_github_backend_update(&client, repo, &version),
                        |error| AppError::update_check_failed("Backend", error),
                    )
                    .await
                },
                move |result| Message::BackendUpdateChecked {
                    request_seq,
                    result: Box::new(result),
                },
            )
        })
    }

    pub(super) fn handle_backend_update_checked(
        &mut self,
        request_seq: u64,
        result: Result<Option<BackendUpdate>, AppError>,
    ) {
        if let AppState::Main(state) = &mut self.state
            && let Some(update) = state.backend_update_check.finish(request_seq, result)
        {
            state.backend_update = update;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Duration;

    use versi_backend::NodeVersion;

    use super::super::test_app;
    use crate::error::AppError;
    use crate::settings::AppUpdateBehavior;
    use crate::state::{RemoteData, RemoteKind};
    use crate::test_fixtures::{advisories, installed, remote, schedule_with_eol_major};

    fn sample(kind: RemoteKind) -> RemoteData {
        match kind {
            RemoteKind::Versions => RemoteData::Versions(vec![remote("v22.10.0", None)]),
            RemoteKind::Schedule => RemoteData::Schedule(schedule_with_eol_major(16)),
            RemoteKind::Metadata => RemoteData::Metadata(HashMap::new()),
            RemoteKind::Advisories => RemoteData::Advisories(advisories("22.x", "^22.5.0")),
        }
    }

    #[test]
    fn a_newer_fetch_makes_the_response_to_the_older_one_stale() {
        let mut app = test_app();

        let _ = app.fetch_all_remote_data();
        let _ = app.fetch_all_remote_data();
        for kind in RemoteKind::ALL {
            app.handle_remote_fetched(kind, 1, Ok(sample(kind)));
        }

        let cache = &app.main_state().available_versions;
        assert!(
            RemoteKind::ALL
                .iter()
                .all(|kind| cache.fetch(*kind).is_loading())
        );
        assert!(cache.versions.is_empty());
        assert!(cache.schedule.is_none());
        assert!(cache.metadata.is_none());
        assert!(cache.security_advisories.is_none());

        for kind in RemoteKind::ALL {
            app.handle_remote_fetched(kind, 2, Ok(sample(kind)));
        }

        let cache = &app.main_state().available_versions;
        assert!(
            !RemoteKind::ALL
                .iter()
                .any(|kind| cache.fetch(*kind).is_loading())
        );
        assert_eq!(cache.latest_by_major[&22], NodeVersion::new(22, 10, 0));
        assert!(cache.schedule.is_some());
        assert!(cache.metadata.is_some());
        assert!(cache.security_advisories.is_some());
    }

    #[test]
    fn fetched_data_updates_the_available_updates_and_the_security_findings() {
        let mut app = test_app();
        app.main_state_mut().env.update_versions(vec![
            installed("v22.3.0", true),
            installed("v16.20.0", false),
        ]);

        let _ = app.fetch_all_remote_data();
        app.handle_remote_fetched(RemoteKind::Schedule, 1, Ok(sample(RemoteKind::Schedule)));
        let findings = &app.main_state().security_findings;
        assert_eq!(findings.len(), 1);
        assert!(findings[&NodeVersion::new(16, 20, 0)].is_eol);

        app.handle_remote_fetched(
            RemoteKind::Advisories,
            1,
            Ok(sample(RemoteKind::Advisories)),
        );
        let findings = &app.main_state().security_findings;
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[&NodeVersion::new(22, 3, 0)].advisory_ids, ["163"]);

        assert_eq!(app.main_state().update_for(22), None);
        app.handle_remote_fetched(RemoteKind::Versions, 1, Ok(sample(RemoteKind::Versions)));
        let update = app
            .main_state()
            .update_for(22)
            .expect("Node 22 has an update");
        assert_eq!(update.to, NodeVersion::new(22, 10, 0));
    }

    #[test]
    fn failed_fetch_keeps_the_data_and_is_not_retried_at_once() {
        let mut app = test_app();
        let failed = || AppError::version_fetch_failed("test", "offline".to_string());

        let _ = app.fetch_remote(RemoteKind::Versions);
        app.handle_remote_fetched(RemoteKind::Versions, 1, Ok(sample(RemoteKind::Versions)));
        let _ = app.fetch_remote(RemoteKind::Versions);
        app.handle_remote_fetched(RemoteKind::Versions, 2, Err(failed()));
        let _ = app.fetch_remote(RemoteKind::Advisories);
        app.handle_remote_fetched(RemoteKind::Advisories, 1, Err(failed()));

        let cache = &app.main_state().available_versions;
        assert_eq!(cache.versions.len(), 1);
        assert_eq!(cache.fetch(RemoteKind::Versions).error(), Some(&failed()));
        let advisories = cache.fetch(RemoteKind::Advisories);
        assert_eq!(advisories.error(), Some(&failed()));
        assert!(!advisories.is_due(Duration::from_secs(3600)));
    }

    #[test]
    fn turning_update_checks_off_drops_the_check_in_flight_and_the_known_update() {
        let update = || versi_core::AppUpdate {
            latest_version: "0.9.1".to_string(),
            release_url: "https://example.com/release".to_string(),
            download: None,
        };
        let mut app = test_app();

        let _ = app.check_for_app_update();
        let _ = app.handle_app_update_checked(1, Ok(Some(update())));
        assert!(app.main_state().app_update.is_some());

        let _ = app.check_for_app_update();
        let _ = app.handle_app_update_behavior_changed(AppUpdateBehavior::DoNotCheck);
        let _ = app.handle_app_update_checked(2, Ok(Some(update())));
        assert!(app.main_state().app_update.is_none());
        assert!(!app.main_state().app_update_check.is_loading());
    }
}
