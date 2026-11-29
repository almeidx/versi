//! Application self-update: download, apply, and restart.

use iced::Task;
use iced::futures::SinkExt;
use log::info;

use versi_core::auto_update::UpdateProgress;

use crate::error::AppError;
use crate::message::Message;
use crate::state::{AppState, AppUpdateState};

use super::Versi;

impl Versi {
    pub(super) fn handle_start_app_update(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        if !state.app_update_state.can_start() {
            return Task::none();
        }
        let Some(download) = state
            .app_update
            .as_ref()
            .and_then(|update| update.download.clone())
        else {
            return Task::none();
        };
        state.app_update_state = AppUpdateState::InProgress(UpdateProgress::Downloading {
            downloaded: 0,
            total: download.size,
        });
        let client = self.http_client.clone();
        let cache_dir = self.paths.cache_dir.clone();

        Task::stream(iced::stream::channel(
            32,
            move |mut sender: iced::futures::channel::mpsc::Sender<Message>| async move {
                let (tx, mut rx) = tokio::sync::mpsc::channel(32);

                // Extracting and applying block, so the update runs on its own task
                // to keep progress flowing.
                let update = tokio::spawn(async move {
                    versi_core::auto_update::download_and_apply(&client, &download, &cache_dir, tx)
                        .await
                });

                while let Some(progress) = rx.recv().await {
                    let _ = sender.send(Message::AppUpdateProgress(progress)).await;
                }

                let result = match update.await {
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

    pub(super) fn handle_app_update_complete(&mut self, result: Result<(), AppError>) {
        if let AppState::Main(state) = &mut self.state {
            state.app_update_state = match result {
                Ok(()) => AppUpdateState::RestartRequired,
                Err(error) => AppUpdateState::Failed(error),
            };
        }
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
    use versi_core::{AppUpdate, UpdateDownload};

    #[test]
    fn update_starts_only_from_idle_or_failed_with_a_download() {
        let update = |has_download: bool| AppUpdate {
            latest_version: "0.10.0".to_string(),
            release_url: "https://example.com/release".to_string(),
            download: has_download.then(|| UpdateDownload {
                url: "https://example.com/download.zip".to_string(),
                size: 42,
                sha256: String::new(),
            }),
        };
        let downloadable = || Some(update(true));
        let failed = || {
            AppUpdateState::Failed(AppError::auto_update_failed(
                "apply",
                "disk full".to_string(),
            ))
        };
        let in_progress = |progress| AppUpdateState::InProgress(progress);
        let started = UpdateProgress::Downloading {
            downloaded: 0,
            total: 42,
        };

        for (initial, app_update, starts) in [
            (AppUpdateState::Idle, downloadable(), true),
            (failed(), downloadable(), true),
            (AppUpdateState::Idle, Some(update(false)), false),
            (AppUpdateState::Idle, None, false),
            (
                in_progress(UpdateProgress::Extracting),
                downloadable(),
                false,
            ),
            (in_progress(UpdateProgress::Applying), downloadable(), false),
            (AppUpdateState::RestartRequired, downloadable(), false),
        ] {
            let mut app = test_app();
            let case = format!("{initial:?}, update: {app_update:?}");
            app.main_state_mut().app_update_state = initial;
            app.main_state_mut().app_update = app_update;

            let _ = app.handle_start_app_update();

            let is_started = matches!(
                app.main_state().app_update_state,
                AppUpdateState::InProgress(progress) if progress == started
            );
            assert_eq!(is_started, starts, "{case}");
        }
    }
}
