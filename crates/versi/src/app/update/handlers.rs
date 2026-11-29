//! Small handlers for settings side effects, periodic ticks, and opening links.

use std::path::PathBuf;
use std::time::Duration;

use iced::Task;
use versi_platform::AppPaths;

use crate::message::Message;
use crate::settings::{AppUpdateBehavior, ShellOptions};
use crate::state::{AppState, AppUpdateState};

use super::super::{Versi, platform};

/// How long a failed operation stays reported above the status bar.
const ERROR_NOTICE_SECS: u64 = 15;
const APP_UPDATE_CHECK_INTERVAL: Duration = Duration::from_hours(6);
const SECURITY_ADVISORY_CHECK_INTERVAL: Duration = Duration::from_hours(24);

fn reveal(file: fn(&AppPaths) -> PathBuf) -> Task<Message> {
    let Ok(paths) = AppPaths::new() else {
        return Task::none();
    };
    let path = file(&paths);
    Task::perform(
        async move { platform::reveal_in_file_manager(&path) },
        |()| Message::NoOp,
    )
}

impl Versi {
    pub(super) fn handle_app_update_behavior_changed(
        &mut self,
        behavior: AppUpdateBehavior,
    ) -> Task<Message> {
        self.settings.app_update_behavior = behavior;
        self.save_settings_with_log();

        if let AppState::Main(state) = &mut self.state
            && behavior == AppUpdateBehavior::DoNotCheck
        {
            state.app_update = None;
            if matches!(state.app_update_state, AppUpdateState::Failed(_)) {
                state.app_update_state = AppUpdateState::Idle;
            }
            state.app_update_check_in_flight = false;
            return Task::none();
        }

        self.handle_check_for_app_update()
    }

    pub(super) fn clear_log_file() -> Task<Message> {
        let Ok(paths) = AppPaths::new() else {
            return Task::none();
        };
        let log_path = paths.log_file();
        Task::perform(
            async move {
                if log_path.exists() {
                    let _ = std::fs::write(&log_path, "");
                }
            },
            |()| Message::LogFileCleared,
        )
    }

    pub(super) fn reveal_log_file() -> Task<Message> {
        reveal(AppPaths::log_file)
    }

    pub(super) fn reveal_settings_file(&self) -> Task<Message> {
        self.save_settings_with_log_sync();
        reveal(AppPaths::settings_file)
    }

    pub(super) fn update_active_shell_options<F>(&mut self, update: F) -> Task<Message>
    where
        F: FnOnce(&mut ShellOptions),
    {
        let backend_kind = self.active_backend_kind();
        update(self.settings.shell_options_for_mut(backend_kind));
        self.save_settings_with_log();
        self.update_shell_flags()
    }

    pub(super) fn handle_animation_tick(&mut self) -> Task<Message> {
        if let AppState::Main(state) = &mut self.state {
            state.refresh_rotation += std::f32::consts::TAU / 40.0;
            if state.refresh_rotation >= std::f32::consts::TAU {
                if state.env.loading {
                    state.refresh_rotation -= std::f32::consts::TAU;
                } else {
                    state.refresh_rotation = 0.0;
                }
            }
        }
        Task::none()
    }

    pub(super) fn handle_tick(&mut self) -> Task<Message> {
        #[cfg(target_os = "linux")]
        if crate::tray::is_tray_active() {
            while gtk::events_pending() {
                gtk::main_iteration();
            }
        }

        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        state.toasts.retain(|t| !t.is_expired(ERROR_NOTICE_SECS));

        let check_app_update = self.settings.app_update_behavior != AppUpdateBehavior::DoNotCheck
            && state.should_check_for_app_updates(APP_UPDATE_CHECK_INTERVAL)
            && matches!(
                state.app_update_state,
                AppUpdateState::Idle | AppUpdateState::Failed(_)
            );
        let check_advisories =
            state.should_check_for_security_advisories(SECURITY_ADVISORY_CHECK_INTERVAL);

        match (check_app_update, check_advisories) {
            (false, false) => Task::none(),
            (true, false) => self.handle_check_for_app_update(),
            (false, true) => self.handle_fetch_security_advisories(),
            (true, true) => Task::batch([
                self.handle_check_for_app_update(),
                self.handle_fetch_security_advisories(),
            ]),
        }
    }

    pub(super) fn open_app_update_url(&self) -> Task<Message> {
        if let AppState::Main(state) = &self.state
            && let Some(update) = &state.app_update
        {
            return super::open_url_task(update.release_url.clone());
        }
        Task::none()
    }

    pub(super) fn open_backend_update_url(&self) -> Task<Message> {
        if let AppState::Main(state) = &self.state
            && let Some(update) = &state.backend_update
        {
            return super::open_url_task(update.release_url.clone());
        }
        Task::none()
    }
}
