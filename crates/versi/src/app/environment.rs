//! Loading the installed versions.

use iced::Task;
use log::{debug, info};

use crate::error::AppError;
use crate::message::Message;
use crate::state::AppState;

use super::Versi;
use super::async_helpers::{FETCH_TIMEOUT, run_with_timeout};

impl Versi {
    pub(super) fn handle_environment_loaded(
        &mut self,
        request_seq: u64,
        result: Result<Vec<versi_backend::InstalledVersion>, AppError>,
    ) -> Task<Message> {
        if let AppState::Main(state) = &mut self.state {
            let env = &mut state.env;
            if env.load_request_seq != request_seq {
                debug!("Ignoring stale installed-versions load {request_seq}");
                return Task::none();
            }
            env.load_cancel_token = None;

            match result {
                Ok(versions) => {
                    info!("Loaded {} installed versions", versions.len());
                    env.update_versions(versions);
                    state.recompute_security_findings();
                }
                Err(error) => {
                    info!("Loading installed versions failed: {error}");
                    env.loading = false;
                    env.error = Some(error);
                }
            }
        }
        self.refresh_tray();

        if self.pending_minimize
            && !self.pending_show
            && let Some(id) = self.window_id
        {
            self.pending_minimize = false;
            let hide_task = if super::platform::is_wayland() {
                iced::window::minimize(id, true)
            } else {
                iced::window::set_mode(id, iced::window::Mode::Hidden)
            };
            return Task::batch([Task::done(Message::HideDockIcon), hide_task]);
        }

        Task::none()
    }

    /// Start loading the installed versions, cancelling any load in flight.
    pub(super) fn load_installed_versions(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };

        let (request_seq, cancel_token) = state.env.prepare_load();
        let backend = state.backend.clone();
        Task::perform(
            async move {
                let load = run_with_timeout(
                    FETCH_TIMEOUT,
                    "Loading versions",
                    backend.list_installed(),
                    AppError::environment_load_failed,
                );
                cancel_token
                    .run_until_cancelled(load)
                    .await
                    .unwrap_or(Err(AppError::operation_cancelled("Loading versions")))
            },
            move |result| Message::EnvironmentLoaded {
                request_seq,
                result,
            },
        )
    }

    pub(super) fn handle_refresh_environment(&mut self) -> Task<Message> {
        if let AppState::Main(state) = &mut self.state {
            state.refresh_rotation = std::f32::consts::TAU / 40.0;
        }
        self.load_installed_versions()
    }
}
