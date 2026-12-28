use std::time::{Duration, Instant};

use iced::Task;

use crate::message::Message;
use crate::state::{
    AppState, AppUpdateState, ContextMenu, Modal, OnboardingState, Page, RemoteKind,
};

use super::{Versi, platform};

/// A second click on the selected row within this time opens its details.
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// How long a failed operation stays reported above the status bar.
const NOTICE_LIFETIME: Duration = Duration::from_secs(15);
const APP_UPDATE_CHECK_INTERVAL: Duration = Duration::from_hours(6);
const SECURITY_ADVISORY_CHECK_INTERVAL: Duration = Duration::from_hours(24);

impl Versi {
    #[allow(clippy::too_many_lines)]
    pub fn update(&mut self, message: Message) -> Task<Message> {
        if message.closes_context_menu()
            && let AppState::Main(state) = &mut self.state
        {
            state.context_menu = None;
        }

        match message {
            Message::TrayHostChecked { available, startup } => {
                self.handle_tray_host_checked(available, startup)
            }
            Message::Initialized(result) => self.handle_initialized(*result),

            Message::EnvironmentLoaded {
                request_seq,
                result,
            } => {
                self.handle_environment_loaded(request_seq, result);
                Task::none()
            }
            Message::RefreshEnvironment => self.handle_refresh_environment(),

            Message::Navigate(page) => self.navigate(page),
            Message::FocusSearch => {
                if let AppState::Main(state) = &mut self.state {
                    state.page = Page::Versions;
                }
                iced::widget::operation::focus(crate::views::versions::SEARCH_INPUT_ID)
            }
            Message::SearchChanged(query) => self.with_main(|state| {
                state.search_query = query;
                state.selected = None;
            }),
            Message::LtsOnlyToggled(value) => self.with_main(|state| state.lts_only = value),
            Message::HideInstalledToggled(value) => {
                self.with_main(|state| state.hide_installed = value)
            }
            Message::VersionGroupToggled { major } => self.with_main(|state| {
                if !state.env.collapsed.remove(&major) {
                    state.env.collapsed.insert(major);
                }
            }),
            Message::SelectVersion(version) => self.with_main(|state| {
                let again = state.selected == Some(version)
                    && state
                        .selected_at
                        .is_some_and(|at| at.elapsed() < DOUBLE_CLICK);
                state.selected = Some(version);
                state.selected_at = Some(Instant::now());
                if again {
                    state.modal = Some(Modal::VersionDetail(version));
                }
            }),
            Message::SelectPreviousVersion => self.move_selection(false),
            Message::SelectNextVersion => self.move_selection(true),
            Message::ActivateSelectedVersion => match self.selected_version() {
                Some((version, true)) => self.handle_set_default(version),
                Some((version, false)) => self.handle_start_install(version),
                None => Task::none(),
            },
            Message::UninstallSelectedVersion => match self.selected_version() {
                Some((version, true)) => self.handle_request_uninstall(version),
                _ => Task::none(),
            },
            Message::ShowVersionDetail(version) => {
                self.with_main(|state| state.modal = Some(Modal::VersionDetail(version)))
            }
            Message::CursorMoved(point) => self.with_main(|state| state.cursor_position = point),
            Message::ShowContextMenu(target) => self.with_main(|state| {
                state.context_menu = Some(ContextMenu {
                    target,
                    position: state.cursor_position,
                });
            }),
            Message::CloseContextMenu => self.with_main(|state| state.context_menu = None),
            Message::ShowKeyboardShortcuts => {
                self.with_main(|state| state.modal = Some(Modal::KeyboardShortcuts))
            }
            Message::Dismiss => self.with_main(|state| {
                let closed = state.context_menu.take().is_some() || state.modal.take().is_some();
                if closed {
                    return;
                }
                if state.page == Page::Versions {
                    state.search_query.clear();
                } else {
                    state.page = Page::Versions;
                }
            }),

            Message::RetryRemoteData => self.fetch_all_remote_data(),
            Message::RemoteFetched {
                kind,
                request_seq,
                result,
            } => {
                self.handle_remote_fetched(kind, request_seq, *result);
                Task::none()
            }

            Message::StartInstall(version) => self.handle_start_install(version),
            Message::InstallProgress { version, progress } => {
                self.handle_install_progress(version, progress);
                Task::none()
            }
            Message::RequestUninstall(version) => self.handle_request_uninstall(version),
            Message::SetDefault(version) => self.handle_set_default(version),
            Message::OperationComplete { operation, result } => {
                self.handle_operation_complete(operation, result)
            }

            Message::OpenUpdateAll => self.with_main(|state| {
                if state.batch.is_none() {
                    state.modal = Some(Modal::UpdateAll { remove_old: false });
                }
            }),
            Message::UpdateAllRemoveOldToggled(value) => self.with_main(|state| {
                if let Some(Modal::UpdateAll { remove_old }) = &mut state.modal {
                    *remove_old = value;
                }
            }),
            Message::ConfirmUpdateAll => self.handle_confirm_update_all(),
            Message::UpdateMajor(major) => self.handle_update_major(major),
            Message::OpenCleanUp => self.with_main(|state| {
                if state.batch.is_none() {
                    state.modal = Some(Modal::CleanUp {
                        older: true,
                        end_of_life: true,
                    });
                }
            }),
            Message::CleanUpOlderToggled(value) => self.with_main(|state| {
                if let Some(Modal::CleanUp { older, .. }) = &mut state.modal {
                    *older = value;
                }
            }),
            Message::CleanUpEndOfLifeToggled(value) => self.with_main(|state| {
                if let Some(Modal::CleanUp { end_of_life, .. }) = &mut state.modal {
                    *end_of_life = value;
                }
            }),
            Message::ConfirmCleanUp => self.handle_confirm_clean_up(),
            Message::RequestRemoveOlder(major) => {
                self.handle_request_remove_older(major);
                Task::none()
            }
            Message::RequestRemoveMajor(major) => {
                self.handle_request_remove_major(major);
                Task::none()
            }
            Message::ConfirmRemove => self.handle_confirm_remove(),
            Message::CancelBatch => {
                self.handle_cancel_batch();
                Task::none()
            }

            Message::DismissNotice(id) => {
                self.with_main(|state| state.notices.retain(|notice| notice.id != id))
            }
            Message::OpenChangelog(version) => {
                open_url_task(format!("https://nodejs.org/en/blog/release/{version}"))
            }
            Message::OpenLink(url) => open_url_task(url),
            Message::CopyToClipboard(text) => iced::clipboard::write(text),

            Message::ThemeChanged(theme) => {
                self.settings.theme = theme;
                self.save_settings();
                Task::none()
            }
            Message::AppUpdateBehaviorChanged(behavior) => {
                self.handle_app_update_behavior_changed(behavior)
            }
            Message::PreferredBackendChanged(kind) => self.handle_preferred_backend_changed(kind),
            Message::TrayBehaviorChanged(behavior) => self.handle_tray_behavior_changed(behavior),
            Message::StartMinimizedToggled(value) => {
                self.settings.start_minimized = value;
                self.save_settings();
                Task::none()
            }
            Message::LaunchAtLoginToggled(value) => {
                self.handle_launch_at_login_toggled(value);
                Task::none()
            }
            Message::DebugLoggingToggled(value) => {
                self.settings.debug_logging = value;
                self.save_settings();
                crate::logging::set_logging_enabled(value);
                Task::none()
            }
            Message::ClearLogFile => self.clear_log_file(),
            Message::RevealLogFile => self.reveal_log_file(),
            Message::RevealSettingsFile => self.reveal_settings_file(),
            Message::LogFileStatsLoaded(size) => self.with_main(|state| state.log_file_size = size),

            Message::ShellFlagToggled(key, value) => self.handle_shell_flag_toggled(key, value),
            Message::ShellSetupChecked {
                backend,
                request_seq,
                results,
            } => {
                self.handle_shell_setup_checked(backend, request_seq, results);
                Task::none()
            }
            Message::ConfigureShell(shell_type) => self.handle_configure_shell(shell_type),
            Message::ShellConfigured {
                backend,
                shell_type,
                result,
            } => {
                self.handle_shell_configured(backend, shell_type, result);
                Task::none()
            }

            Message::ShellFlagsApplied(result) => {
                self.handle_shell_flags_applied(result);
                Task::none()
            }

            Message::OnboardingNext => self.handle_onboarding_next(),
            Message::OnboardingBack => {
                self.handle_onboarding_back();
                Task::none()
            }
            Message::OnboardingSelectBackend(kind) => {
                self.handle_onboarding_select_backend(kind);
                Task::none()
            }
            Message::OnboardingInstallBackend => {
                self.with_onboarding(|state| state.confirming_unsafe_install = true)
            }
            Message::OnboardingConfirmInstallBackend => {
                self.handle_onboarding_confirm_install_backend()
            }
            Message::OnboardingCancelInstallBackend => {
                self.with_onboarding(|state| state.confirming_unsafe_install = false)
            }
            Message::OnboardingBackendInstallResult(result) => {
                self.handle_onboarding_backend_install_result(result)
            }

            Message::AnimationTick => {
                self.handle_animation_tick();
                Task::none()
            }
            Message::Tick => self.handle_tick(),
            Message::WindowEvent(
                iced::window::Event::CloseRequested | iced::window::Event::Closed,
            )
            | Message::CloseWindow => self.handle_window_close(),
            Message::WindowEvent(iced::window::Event::Resized(size)) => {
                self.window_size = Some(size);
                Task::none()
            }
            Message::WindowEvent(iced::window::Event::Moved(point)) => {
                self.window_position = Some(point);
                Task::none()
            }
            Message::WindowEvent(_) => Task::none(),
            Message::WindowOpened(id) => self.handle_window_opened(id),
            Message::HideDockIcon => {
                platform::set_dock_visible(false);
                Task::none()
            }
            Message::TrayEvent(event) => self.handle_tray_event(event),
            Message::SystemThemeChanged(mode) => {
                self.system_theme_mode = mode;
                Task::none()
            }

            Message::AppUpdateChecked {
                request_seq,
                result,
            } => self.handle_app_update_checked(request_seq, *result),
            Message::OpenAppUpdate => self.with_main_task(|state| {
                state
                    .app_update
                    .as_ref()
                    .map(|update| open_url_task(update.release_url.clone()))
            }),
            Message::StartAppUpdate => self.handle_start_app_update(),
            Message::AppUpdateProgress(progress) => self.with_main(|state| {
                state.app_update_state = AppUpdateState::InProgress(progress);
            }),
            Message::AppUpdateComplete(result) => {
                self.handle_app_update_complete(*result);
                Task::none()
            }
            Message::RestartApp => self.handle_restart_app(),
            Message::BackendUpdateChecked {
                request_seq,
                result,
            } => {
                self.handle_backend_update_checked(request_seq, *result);
                Task::none()
            }
            Message::OpenBackendUpdate => self.with_main_task(|state| {
                state
                    .backend_update
                    .as_ref()
                    .map(|update| open_url_task(update.release_url.clone()))
            }),
        }
    }

    fn with_main(&mut self, change: impl FnOnce(&mut crate::state::MainState)) -> Task<Message> {
        if let AppState::Main(state) = &mut self.state {
            change(state);
        }
        Task::none()
    }

    fn with_main_task(
        &self,
        task: impl FnOnce(&crate::state::MainState) -> Option<Task<Message>>,
    ) -> Task<Message> {
        match &self.state {
            AppState::Main(state) => task(state).unwrap_or_else(Task::none),
            _ => Task::none(),
        }
    }

    fn with_onboarding(&mut self, change: impl FnOnce(&mut OnboardingState)) -> Task<Message> {
        if let AppState::Onboarding(state) = &mut self.state {
            change(state);
        }
        Task::none()
    }

    pub(super) fn navigate(&mut self, page: Page) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        state.page = page;
        if page != Page::Settings {
            return Task::none();
        }
        Task::batch([self.check_shell_setup(), self.load_log_file_size()])
    }

    fn move_selection(&mut self, forward: bool) -> Task<Message> {
        self.with_main(|state| {
            if state.page != Page::Versions || state.modal.is_some() {
                return;
            }
            let versions = state.visible_versions();
            let Some(last) = versions.len().checked_sub(1) else {
                return;
            };
            let current = state
                .selected
                .and_then(|selected| versions.iter().position(|version| *version == selected));
            let next = match (current, forward) {
                (Some(index), true) => (index + 1).min(last),
                (Some(index), false) => index.saturating_sub(1),
                (None, true) => 0,
                (None, false) => last,
            };
            state.selected = Some(versions[next]);
            state.selected_at = None;
        })
    }

    /// The selected version and whether it is installed, when the list can act on it.
    fn selected_version(&self) -> Option<(versi_backend::NodeVersion, bool)> {
        let AppState::Main(state) = &self.state else {
            return None;
        };
        if state.page != Page::Versions || state.modal.is_some() {
            return None;
        }
        let version = state.selected?;
        Some((version, state.env.installed_set.contains(&version)))
    }

    /// Housekeeping, about once a second: tray events, expired notices, the date and periodic
    /// checks.
    fn handle_tick(&mut self) -> Task<Message> {
        if crate::tray::is_tray_active() {
            platform::pump_tray_events();
        }

        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        state
            .notices
            .retain(|notice| !notice.is_older_than(NOTICE_LIFETIME));

        let today = chrono::Utc::now().date_naive();
        let day_changed = state.today != today;
        state.today = today;
        let check_app_update = state.app_update_check.is_due(APP_UPDATE_CHECK_INTERVAL);
        let check_advisories = state
            .available_versions
            .fetch(RemoteKind::Advisories)
            .is_due(SECURITY_ADVISORY_CHECK_INTERVAL);

        if day_changed {
            self.refresh_derived();
        }
        let mut tasks = Vec::new();
        if check_app_update {
            tasks.push(self.check_for_app_update());
        }
        if check_advisories {
            tasks.push(self.fetch_remote(RemoteKind::Advisories));
        }
        Task::batch(tasks)
    }
}

fn open_url_task(url: String) -> Task<Message> {
    if !url.starts_with("https://") {
        log::warn!("Blocked open request for non-HTTPS URL: {url}");
        return Task::none();
    }
    Task::future(async move {
        let _ = open::that(&url);
    })
    .discard()
}

#[cfg(test)]
mod tests {
    use super::super::test_app;
    use super::*;
    use crate::state::{MenuTarget, RemoteData};
    use crate::test_fixtures::{installed, schedule_with_eol_major};
    use versi_backend::NodeVersion;

    #[test]
    fn context_menu_closes_on_any_user_action_but_survives_background_messages() {
        let mut app = test_app();
        let _ = app.update(Message::ShowContextMenu(MenuTarget::Major(22)));
        assert!(app.main_state().context_menu.is_some());

        let _ = app.update(Message::Tick);
        assert!(app.main_state().context_menu.is_some());

        let _ = app.update(Message::VersionGroupToggled { major: 22 });
        assert!(app.main_state().context_menu.is_none());
    }

    #[test]
    fn arrow_keys_walk_the_expanded_installed_versions_and_stop_at_the_ends() {
        let mut app = test_app();
        app.main_state_mut().env.update_versions(vec![
            installed("v22.2.0", false),
            installed("v22.1.0", false),
            installed("v20.1.0", false),
        ]);
        let _ = app.update(Message::VersionGroupToggled { major: 20 });
        let expanded: Vec<NodeVersion> = app.main_state().visible_versions();
        assert_eq!(expanded.len(), 2);

        let _ = app.update(Message::SelectNextVersion);
        assert_eq!(app.main_state().selected, Some(expanded[0]));

        let _ = app.update(Message::SelectPreviousVersion);
        assert_eq!(app.main_state().selected, Some(expanded[0]));

        for _ in 0..10 {
            let _ = app.update(Message::SelectNextVersion);
        }
        assert_eq!(app.main_state().selected, expanded.last().copied());
    }

    #[test]
    fn escape_closes_the_menu_or_dialog_before_anything_else() {
        let mut app = test_app();
        let state = app.main_state_mut();
        state.modal = Some(Modal::KeyboardShortcuts);
        state.search_query = "22".to_string();

        let _ = app.update(Message::Dismiss);
        assert!(app.main_state().modal.is_none());
        assert_eq!(app.main_state().search_query, "22");

        let _ = app.update(Message::ShowContextMenu(MenuTarget::Major(22)));
        let _ = app.update(Message::Dismiss);
        assert!(app.main_state().context_menu.is_none());
        assert_eq!(app.main_state().search_query, "22");
    }

    #[test]
    fn a_new_day_updates_which_release_lines_are_end_of_life() {
        let mut app = test_app();
        let state = app.main_state_mut();
        state.today = chrono::NaiveDate::from_ymd_opt(2020, 6, 1).expect("valid date");
        state.env.update_versions(vec![installed("v16.20.0", true)]);
        state
            .available_versions
            .store(RemoteData::Schedule(schedule_with_eol_major(16)));
        app.refresh_derived();
        assert!(app.main_state().security_findings.is_empty());

        let _ = app.update(Message::Tick);

        let finding = &app.main_state().security_findings[&NodeVersion::new(16, 20, 0)];
        assert!(finding.is_eol);
    }

    #[test]
    fn escape_leaves_the_page_then_clears_the_search() {
        let mut app = test_app();
        let state = app.main_state_mut();
        state.page = Page::About;
        state.search_query = "22".to_string();

        let _ = app.update(Message::Dismiss);
        assert_eq!(app.main_state().page, Page::Versions);
        assert_eq!(app.main_state().search_query, "22");

        let _ = app.update(Message::Dismiss);
        assert_eq!(app.main_state().search_query, "");
    }

    #[test]
    fn second_click_on_the_selected_row_opens_its_details() {
        let mut app = test_app();
        let version = NodeVersion::new(22, 1, 0);

        let _ = app.update(Message::SelectVersion(version));
        assert!(app.main_state().modal.is_none());

        let _ = app.update(Message::SelectVersion(version));
        assert!(matches!(
            app.main_state().modal,
            Some(Modal::VersionDetail(v)) if v == version
        ));
    }
}
