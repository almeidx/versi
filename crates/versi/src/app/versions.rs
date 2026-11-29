//! Remote data (the release list, release schedule, version metadata and
//! security advisories) and the app and backend update checks.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use iced::Task;
use log::debug;
use tokio_util::sync::CancellationToken;
use versi_backend::{BackendUpdate, RemoteVersion};
use versi_core::{
    AppUpdate, ReleaseSchedule, SecurityAdvisory, VersionMeta, check_for_update,
    fetch_release_schedule, fetch_security_advisories, fetch_version_metadata,
};

use crate::cache::CacheSnapshot;
use crate::error::{AppError, AppErrorDetail};
use crate::message::Message;
use crate::settings::AppUpdateBehavior;
use crate::state::{AppState, AppUpdateState, MainState};

use super::Versi;
use super::async_helpers::{FETCH_TIMEOUT, retry_with_delays, run_with_timeout};

/// Seconds to wait before each attempt at a remote fetch.
const RETRY_DELAYS_SECS: &[u64] = &[0, 2, 5, 15];

/// Run `fetch(source)` with retries until it succeeds or the request is
/// cancelled, and report the outcome with the request's sequence number.
fn fetch_task<S, T, E, Fut>(
    (cancel_token, request_seq): (CancellationToken, u64),
    resource: &'static str,
    source: S,
    fetch: impl Fn(S) -> Fut + Send + 'static,
    to_message: impl FnOnce(u64, Result<T, AppError>) -> Message + Send + 'static,
) -> Task<Message>
where
    S: Clone + Send + 'static,
    T: Send + 'static,
    E: Into<AppErrorDetail>,
    Fut: Future<Output = Result<T, E>> + Send,
{
    Task::perform(
        async move {
            let attempts = retry_with_delays(resource, RETRY_DELAYS_SECS, move || {
                run_with_timeout(
                    FETCH_TIMEOUT,
                    resource,
                    fetch(source.clone()),
                    move |error| AppError::version_fetch_failed(resource, error),
                )
            });
            cancel_token
                .run_until_cancelled(attempts)
                .await
                .unwrap_or(Err(AppError::operation_cancelled(resource)))
        },
        move |result| to_message(request_seq, result),
    )
}

/// Queue the remote data for saving, so the next start can show it at once.
fn save_cache(state: &MainState) {
    let cache = &state.available_versions;
    CacheSnapshot {
        remote_versions: Arc::clone(&cache.versions),
        release_schedule: cache.schedule.clone(),
        version_metadata: cache.metadata.clone(),
        security_advisories: cache.security_advisories.clone(),
    }
    .save_in_background();
}

impl Versi {
    pub(super) fn handle_fetch_remote_versions(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let cache = &mut state.available_versions;
        cache.loading = true;
        cache.remote.error = None;
        fetch_task(
            cache.remote.start(),
            "Remote versions",
            state.backend.clone(),
            |backend| async move { backend.list_remote().await },
            |request_seq, result| Message::RemoteVersionsFetched {
                request_seq,
                result,
            },
        )
    }

    pub(super) fn handle_remote_versions_fetched(
        &mut self,
        request_seq: u64,
        result: Result<Vec<RemoteVersion>, AppError>,
    ) {
        let AppState::Main(state) = &mut self.state else {
            return;
        };
        let cache = &mut state.available_versions;
        if !cache.remote.accept(request_seq) {
            debug!("Ignoring stale remote versions response {request_seq}");
            return;
        }

        cache.loading = false;
        match result {
            Ok(versions) => {
                cache.set_versions(versions);
                let env = &state.env;
                let has_update = env.installed_versions.iter().any(|installed| {
                    cache
                        .latest_by_major
                        .get(&installed.version.major)
                        .is_some_and(|latest| !env.installed_set.contains(latest))
                });
                super::platform::set_update_badge(has_update);

                save_cache(state);
            }
            Err(error) => cache.remote.error = Some(error),
        }
    }

    pub(super) fn handle_fetch_release_schedule(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let request = &mut state.available_versions.schedule_fetch;
        request.error = None;
        fetch_task(
            request.start(),
            "Release schedule",
            self.http_client.clone(),
            |client| async move { fetch_release_schedule(&client).await },
            |request_seq, result| Message::ReleaseScheduleFetched {
                request_seq,
                result: Box::new(result),
            },
        )
    }

    pub(super) fn handle_release_schedule_fetched(
        &mut self,
        request_seq: u64,
        result: Result<ReleaseSchedule, AppError>,
    ) {
        let AppState::Main(state) = &mut self.state else {
            return;
        };
        let cache = &mut state.available_versions;
        if !cache.schedule_fetch.accept(request_seq) {
            debug!("Ignoring stale release schedule response {request_seq}");
            return;
        }

        match result {
            Ok(schedule) => {
                cache.schedule = Some(schedule);
                save_cache(state);
                state.recompute_security_findings();
            }
            Err(error) => cache.schedule_fetch.error = Some(error),
        }
    }

    pub(super) fn handle_fetch_version_metadata(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let request = &mut state.available_versions.metadata_fetch;
        request.error = None;
        fetch_task(
            request.start(),
            "Version metadata",
            self.http_client.clone(),
            |client| async move { fetch_version_metadata(&client).await },
            |request_seq, result| Message::VersionMetadataFetched {
                request_seq,
                result: Box::new(result),
            },
        )
    }

    pub(super) fn handle_version_metadata_fetched(
        &mut self,
        request_seq: u64,
        result: Result<HashMap<String, VersionMeta>, AppError>,
    ) {
        let AppState::Main(state) = &mut self.state else {
            return;
        };
        let cache = &mut state.available_versions;
        if !cache.metadata_fetch.accept(request_seq) {
            debug!("Ignoring stale version metadata response {request_seq}");
            return;
        }

        match result {
            Ok(metadata) => {
                cache.metadata = Some(Arc::new(metadata));
                save_cache(state);
            }
            Err(error) => cache.metadata_fetch.error = Some(error),
        }
    }

    pub(super) fn handle_fetch_security_advisories(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        let request = &mut state.available_versions.security_fetch;
        request.error = None;
        fetch_task(
            request.start(),
            "Security advisories",
            self.http_client.clone(),
            |client| async move { fetch_security_advisories(&client).await },
            |request_seq, result| Message::SecurityAdvisoriesFetched {
                request_seq,
                result: Box::new(result),
            },
        )
    }

    pub(super) fn handle_security_advisories_fetched(
        &mut self,
        request_seq: u64,
        result: Result<HashMap<String, SecurityAdvisory>, AppError>,
    ) {
        let AppState::Main(state) = &mut self.state else {
            return;
        };
        let cache = &mut state.available_versions;
        if !cache.security_fetch.accept(request_seq) {
            debug!("Ignoring stale security advisories response {request_seq}");
            return;
        }

        // A failed check counts too, so it is not repeated on every tick.
        cache.security_last_checked_at = Some(Instant::now());
        match result {
            Ok(advisories) => {
                cache.set_security_advisories(Arc::new(advisories));
                save_cache(state);
                state.recompute_security_findings();
            }
            Err(error) => cache.security_fetch.error = Some(error),
        }
    }

    pub(super) fn handle_check_for_app_update(&mut self) -> Task<Message> {
        if self.settings.app_update_behavior == AppUpdateBehavior::DoNotCheck {
            return Task::none();
        }

        if let AppState::Main(state) = &mut self.state {
            if state.app_update_check_in_flight {
                return Task::none();
            }
            state.app_update_check_in_flight = true;
        }

        let client = self.http_client.clone();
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
            |result| Message::AppUpdateChecked(Box::new(result)),
        )
    }

    pub(super) fn handle_app_update_checked(
        &mut self,
        result: Result<Option<AppUpdate>, AppError>,
    ) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        state.app_update_check_in_flight = false;
        state.app_update_last_checked_at = Some(Instant::now());

        let behavior = self.settings.app_update_behavior;
        if behavior == AppUpdateBehavior::DoNotCheck {
            state.app_update = None;
            return Task::none();
        }

        match result {
            Ok(update) => {
                let auto_start = behavior == AppUpdateBehavior::AutomaticallyUpdate
                    && update.as_ref().is_some_and(|u| u.download_url.is_some())
                    && matches!(
                        state.app_update_state,
                        AppUpdateState::Idle | AppUpdateState::Failed(_)
                    );
                state.app_update = update;
                if auto_start {
                    return Task::done(Message::StartAppUpdate);
                }
            }
            Err(error) => debug!("App update check failed: {error}"),
        }
        Task::none()
    }

    pub(super) fn handle_check_for_backend_update(&mut self) -> Task<Message> {
        let AppState::Main(state) = &self.state else {
            return Task::none();
        };
        let Some(version) = state.backend_detection.version.clone() else {
            return Task::none();
        };
        let detection = state.backend_detection.clone();
        let client = self.http_client.clone();
        let provider = self.provider_for_kind(state.backend_name);
        Task::perform(
            async move {
                provider
                    .check_for_update(&client, &version, &detection)
                    .await
                    .map_err(|error| AppError::update_check_failed("Backend", error))
            },
            |result| Message::BackendUpdateChecked(Box::new(result)),
        )
    }

    pub(super) fn handle_backend_update_checked(
        &mut self,
        result: Result<Option<BackendUpdate>, AppError>,
    ) {
        if let AppState::Main(state) = &mut self.state {
            match result {
                Ok(update) => state.backend_update = update,
                Err(error) => debug!("Backend update check failed: {error}"),
            }
        }
    }
}

#[cfg(test)]
mod tests;
