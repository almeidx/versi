//! Loading the installed versions.

use iced::Task;
use log::info;

use crate::error::AppError;
use crate::message::Message;
use crate::state::AppState;

use super::Versi;
use super::async_helpers::{FETCH_TIMEOUT, run_with_timeout};

/// How far the refresh icon turns per animation frame.
const REFRESH_ROTATION_STEP: f32 = std::f32::consts::TAU / 40.0;

impl Versi {
    pub(super) fn handle_environment_loaded(
        &mut self,
        request_seq: u64,
        result: Result<Vec<versi_backend::InstalledVersion>, AppError>,
    ) {
        if let AppState::Main(state) = &mut self.state
            && let Some(versions) = state.env.load.finish(request_seq, result)
        {
            info!("Loaded {} installed versions", versions.len());
            state.env.update_versions(versions);
            self.refresh_derived();
        }
    }

    /// Start loading the installed versions, superseding a load in flight.
    pub(super) fn load_installed_versions(&mut self) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };

        let backend = state.backend.clone();
        state.env.load.start(|request_seq| {
            Task::perform(
                async move {
                    run_with_timeout(
                        FETCH_TIMEOUT,
                        "Loading versions",
                        backend.list_installed(),
                        AppError::environment_load_failed,
                    )
                    .await
                },
                move |result| Message::EnvironmentLoaded {
                    request_seq,
                    result,
                },
            )
        })
    }

    /// Reload the installed versions, with the refresh icon spinning until they arrive.
    pub(super) fn handle_refresh_environment(&mut self) -> Task<Message> {
        if let AppState::Main(state) = &mut self.state {
            state.refresh_rotation = REFRESH_ROTATION_STEP;
        }
        self.load_installed_versions()
    }

    pub(super) fn handle_animation_tick(&mut self) {
        if let AppState::Main(state) = &mut self.state {
            state.refresh_rotation += REFRESH_ROTATION_STEP;
            if state.refresh_rotation >= std::f32::consts::TAU {
                if state.env.load.is_loading() {
                    state.refresh_rotation -= std::f32::consts::TAU;
                } else {
                    state.refresh_rotation = 0.0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_app;
    use crate::error::AppError;
    use crate::message::Message;
    use crate::test_fixtures::installed;

    #[test]
    fn installed_versions_come_from_the_newest_load_and_a_failure_keeps_the_list() {
        let mut app = test_app();
        let _ = app.load_installed_versions();
        let _ = app.load_installed_versions();

        let _ = app.update(Message::EnvironmentLoaded {
            request_seq: 1,
            result: Ok(vec![installed("v18.0.0", true)]),
        });
        assert!(app.main_state().env.installed_versions.is_empty());
        assert!(app.main_state().env.load.is_loading());

        let _ = app.update(Message::EnvironmentLoaded {
            request_seq: 2,
            result: Ok(vec![installed("v20.11.0", true)]),
        });
        assert_eq!(app.main_state().env.installed_versions.len(), 1);

        let _ = app.load_installed_versions();
        let _ = app.update(Message::EnvironmentLoaded {
            request_seq: 3,
            result: Err(AppError::environment_load_failed("boom".to_string())),
        });
        let env = &app.main_state().env;
        assert!(env.load.error.is_some());
        assert_eq!(env.installed_versions.len(), 1);
    }
}
