//! Application self-update: download, apply, and restart.
//!
//! Handles messages: `StartAppUpdate`, `AppUpdateProgress`, `AppUpdateExtracting`,
//! `AppUpdateApplying`, `AppUpdateComplete`, `RestartApp`

use iced::Task;
use iced::futures::SinkExt;
use log::info;

use versi_core::auto_update::{ApplyResult, UpdateProgress};

use crate::error::AppError;
use crate::message::Message;
use crate::state::{AppState, AppUpdateState};

use super::Versi;

impl Versi {
    pub(super) fn handle_start_app_update(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        if !matches!(
            state.app_update_state,
            AppUpdateState::Idle | AppUpdateState::Failed(_)
        ) {
            return Task::none();
        }
        let Some(update) = &state.app_update else {
            return Task::none();
        };
        let Some(url) = update.download_url.clone() else {
            return Task::none();
        };
        let expected_sha256 = update.download_sha256.clone();
        state.app_update_state = AppUpdateState::Downloading {
            downloaded: 0,
            total: update.download_size.unwrap_or(0),
        };
        let client = self.http_client.clone();

        Task::stream(iced::stream::channel(
            32,
            move |mut sender: iced::futures::channel::mpsc::Sender<Message>| async move {
                let (tx, mut rx) = tokio::sync::mpsc::channel(32);

                // Extracting and applying block, so the download runs on its own task
                // to keep progress flowing.
                let download = tokio::spawn(async move {
                    versi_core::auto_update::download_and_apply(
                        &client,
                        &url,
                        expected_sha256.as_deref(),
                        tx,
                    )
                    .await
                });

                while let Some(progress) = rx.recv().await {
                    let message = match progress {
                        UpdateProgress::Downloading { downloaded, total } => {
                            Message::AppUpdateProgress { downloaded, total }
                        }
                        UpdateProgress::Extracting => Message::AppUpdateExtracting,
                        UpdateProgress::Applying => Message::AppUpdateApplying,
                    };
                    let _ = sender.send(message).await;
                }

                let result = match download.await {
                    Ok(result) => {
                        result.map_err(|error| AppError::auto_update_failed("apply", error))
                    }
                    Err(error) => Err(AppError::auto_update_failed(
                        "task join",
                        format!("update task panicked: {error}"),
                    )),
                };
                let _ = sender
                    .send(Message::AppUpdateComplete(Box::new(result)))
                    .await;
            },
        ))
    }

    pub(super) fn handle_app_update_progress(&mut self, downloaded: u64, total: u64) {
        if let AppState::Main(state) = &mut self.state {
            state.app_update_state = AppUpdateState::Downloading { downloaded, total };
        }
    }

    pub(super) fn handle_app_update_extracting(&mut self) {
        if let AppState::Main(state) = &mut self.state {
            state.app_update_state = AppUpdateState::Extracting;
        }
    }

    pub(super) fn handle_app_update_applying(&mut self) {
        if let AppState::Main(state) = &mut self.state {
            state.app_update_state = AppUpdateState::Applying;
        }
    }

    pub(super) fn handle_app_update_complete(
        &mut self,
        result: Result<ApplyResult, AppError>,
    ) -> Task<Message> {
        if let AppState::Main(state) = &mut self.state {
            state.app_update_state = match result {
                Ok(ApplyResult::RestartRequired) => AppUpdateState::RestartRequired,
                Ok(ApplyResult::ExitForInstaller) => return iced::exit(),
                Err(error) => AppUpdateState::Failed(error),
            };
        }
        Task::none()
    }

    pub(super) fn handle_restart_app(&mut self) -> Task<Message> {
        info!("Restarting app for update");
        if let Err(error) = versi_core::auto_update::restart_app() {
            if let AppState::Main(state) = &mut self.state {
                state.app_update_state =
                    AppUpdateState::Failed(AppError::auto_update_failed("restart", error));
            }
            return Task::none();
        }
        iced::exit()
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_app;
    use super::*;
    use versi_core::AppUpdate;

    #[test]
    fn update_starts_only_from_idle_or_failed_with_a_download() {
        let update = |download_url: Option<&str>| AppUpdate {
            current_version: "0.9.0".to_string(),
            latest_version: "0.10.0".to_string(),
            release_url: "https://example.com/release".to_string(),
            release_notes: None,
            download_url: download_url.map(str::to_string),
            download_size: Some(42),
            download_sha256: None,
        };
        let downloadable = || Some(update(Some("https://example.com/download.zip")));
        let failed = || AppUpdateState::Failed(AppError::auto_update_failed("apply", "disk full"));
        let in_progress = AppUpdateState::Downloading {
            downloaded: 5,
            total: 10,
        };

        for (initial, app_update, starts) in [
            (AppUpdateState::Idle, downloadable(), true),
            (failed(), downloadable(), true),
            (AppUpdateState::Idle, Some(update(None)), false),
            (AppUpdateState::Idle, None, false),
            (in_progress, downloadable(), false),
            (AppUpdateState::Extracting, downloadable(), false),
            (AppUpdateState::Applying, downloadable(), false),
            (AppUpdateState::RestartRequired, downloadable(), false),
        ] {
            let mut app = test_app();
            let case = format!("{initial:?}, update: {app_update:?}");
            app.main_state_mut().app_update_state = initial;
            app.main_state_mut().app_update = app_update;

            let _ = app.handle_start_app_update();

            let started = matches!(
                app.main_state().app_update_state,
                AppUpdateState::Downloading {
                    downloaded: 0,
                    total: 42
                }
            );
            assert_eq!(started, starts, "{case}");
        }
    }
}
