use std::time::Duration;

use iced::Task;

use crate::message::Message;
use crate::state::{AppState, Modal, Notice, OnboardingState, Overlay, Page, RemoteKind};

use super::{Versi, platform};

/// How long a failed operation stays reported above the status bar while the window shows.
const NOTICE_LIFETIME: Duration = Duration::from_secs(15);
const APP_UPDATE_CHECK_INTERVAL: Duration = Duration::from_hours(6);
const SECURITY_ADVISORY_CHECK_INTERVAL: Duration = Duration::from_hours(24);

impl Versi {
    /// Handles `message`, and restarts into an update when that ends the wait for it.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        // The process is about to exit, which would cut off whatever starts now.
        if self.app_update.is_restarting() {
            return Task::none();
        }
        let blocker = self.restart_blocker();
        let task = self.handle_message(message);
        if self.restart_when_idle(blocker) {
            iced::exit()
        } else {
            task
        }
    }

    #[allow(clippy::too_many_lines)]
    fn handle_message(&mut self, message: Message) -> Task<Message> {
        // This is also all that `CloseContextMenu` does.
        if message.closes_context_menu()
            && let AppState::Main(state) = &mut self.state
        {
            state.close_menu();
        }

        match message {
            Message::TrayHostChecked {
                request_seq,
                available,
                startup,
            } => self.handle_tray_host_checked(request_seq, available, startup),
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
            Message::SearchChanged(query) => self.with_main(|state| state.set_search_query(query)),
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
                if state.selection.click(version) {
                    state.overlay = Some(Overlay::Dialog(Modal::VersionDetail(version)));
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
            Message::ShowVersionDetail(version) => self.with_main(|state| {
                state.overlay = Some(Overlay::Dialog(Modal::VersionDetail(version)));
            }),
            Message::CursorMoved(point) => self.with_main(|state| state.cursor_position = point),
            // The list of a new window reports that it is at the top before it is scrolled to
            // where the last one was.
            Message::ListScrolled(_) if !self.window.is_open() => Task::none(),
            Message::ListScrolled(offset) => self.with_main(|state| state.list_offset = offset),
            Message::ShowContextMenu(target) => self.with_main(|state| state.open_menu(target)),
            Message::ShowKeyboardShortcuts => self.with_main(|state| {
                state.overlay = Some(Overlay::Dialog(Modal::KeyboardShortcuts));
            }),
            Message::Dismiss => self.with_main(|state| {
                if state.overlay.take().is_some() {
                    return;
                }
                if state.page == Page::Versions {
                    state.set_search_query(String::new());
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
                if state.operation_queue.batch().is_none() {
                    state.overlay = Some(Overlay::Dialog(Modal::UpdateAll { remove_old: false }));
                }
            }),
            Message::UpdateAllRemoveOldToggled(value) => self.with_main(|state| {
                if let Some(Overlay::Dialog(Modal::UpdateAll { remove_old })) = &mut state.overlay {
                    *remove_old = value;
                }
            }),
            Message::ConfirmUpdateAll => self.handle_confirm_update_all(),
            Message::UpdateMajor(major) => self.handle_update_major(major),
            Message::OpenCleanUp => self.with_main(|state| {
                if state.operation_queue.batch().is_none() {
                    state.overlay = Some(Overlay::Dialog(Modal::CleanUp {
                        older: true,
                        end_of_life: true,
                    }));
                }
            }),
            Message::CleanUpOlderToggled(value) => self.with_main(|state| {
                if let Some(Overlay::Dialog(Modal::CleanUp { older, .. })) = &mut state.overlay {
                    *older = value;
                }
            }),
            Message::CleanUpEndOfLifeToggled(value) => self.with_main(|state| {
                if let Some(Overlay::Dialog(Modal::CleanUp { end_of_life, .. })) =
                    &mut state.overlay
                {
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
            Message::ShellConfigWritten(result) => self.handle_shell_config_written(result),

            Message::OnboardingNext => self.handle_onboarding_next(),
            Message::OnboardingBack => self.with_onboarding(OnboardingState::go_back),
            Message::OnboardingSelectBackend(kind) => {
                self.handle_onboarding_select_backend(kind);
                Task::none()
            }
            Message::OnboardingInstallBackend => {
                self.with_onboarding(OnboardingState::request_install)
            }
            Message::OnboardingConfirmInstallBackend => {
                self.handle_onboarding_confirm_install_backend()
            }
            Message::OnboardingCancelInstallBackend => {
                self.with_onboarding(OnboardingState::cancel_install)
            }
            Message::OnboardingBackendInstallResult(result) => {
                self.handle_onboarding_backend_install_result(result)
            }

            Message::AnimationTick => {
                self.handle_animation_tick();
                Task::none()
            }
            Message::Tick => self.handle_tick(),
            Message::WindowEvent(id, event) if self.window.is_current(id) => {
                self.handle_window_event(&event)
            }
            Message::CloseContextMenu | Message::WindowEvent(..) => Task::none(),
            Message::CloseWindow => self.handle_window_close(),
            Message::WindowOpened(id) => self.handle_window_opened(id),
            Message::WindowMaximized(maximized) => {
                self.window_maximized = maximized;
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
            Message::OpenAppUpdate => match self.app_update.update() {
                Some(update) => open_url_task(update.release_url.clone()),
                None => Task::none(),
            },
            Message::StartAppUpdate => self.handle_start_app_update(),
            Message::AppUpdateProgress(progress) => {
                self.app_update.advance(progress);
                Task::none()
            }
            Message::AppUpdateComplete(result) => {
                self.app_update.finish(*result);
                Task::none()
            }
            Message::RestartApp => {
                self.handle_restart_app();
                Task::none()
            }
            Message::CancelRestart => {
                self.app_update.cancel_restart();
                Task::none()
            }
            Message::BackendUpdateChecked {
                request_seq,
                result,
            } => {
                self.handle_backend_update_checked(request_seq, *result);
                Task::none()
            }
            Message::OpenBackendUpdate => {
                if let AppState::Main(state) = &self.state
                    && let Some(update) = &state.backend_update
                {
                    open_url_task(update.release_url.clone())
                } else {
                    Task::none()
                }
            }
        }
    }

    fn with_main(&mut self, change: impl FnOnce(&mut crate::state::MainState)) -> Task<Message> {
        if let AppState::Main(state) = &mut self.state {
            change(state);
        }
        Task::none()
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
            if state.page != Page::Versions || matches!(state.overlay, Some(Overlay::Dialog(_))) {
                return;
            }
            let versions = state.visible_versions();
            let Some(last) = versions.len().checked_sub(1) else {
                return;
            };
            let current = versions
                .iter()
                .position(|version| state.selection.is_on(*version));
            let next = match (current, forward) {
                (Some(index), true) => (index + 1).min(last),
                (Some(index), false) => index.saturating_sub(1),
                (None, true) => 0,
                (None, false) => last,
            };
            state.selection.move_to(versions[next]);
        })
    }

    /// The selected version and whether it is installed, when the list can act on it.
    fn selected_version(&self) -> Option<(versi_backend::NodeVersion, bool)> {
        let AppState::Main(state) = &self.state else {
            return None;
        };
        if state.page != Page::Versions || matches!(state.overlay, Some(Overlay::Dialog(_))) {
            return None;
        }
        let version = state.selected_version()?;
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
        if self.window.is_showing() {
            state
                .notices
                .retain(|notice| !notice.is_older_than(NOTICE_LIFETIME));
        } else {
            state.notices.iter_mut().for_each(Notice::restart);
        }

        let today = chrono::Utc::now().date_naive();
        let day_changed = state.today != today;
        state.today = today;
        let check_app_update = self.app_update_check.is_due(APP_UPDATE_CHECK_INTERVAL);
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
    use std::time::Instant;

    use super::super::test_app;
    use super::*;
    use crate::error::AppError;
    use crate::settings::AppUpdateBehavior;
    use crate::state::{MenuTarget, Operation, RemoteData, Selection, WindowState};
    use crate::test_fixtures::{installed, remote, schedule_with_eol_major};
    use crate::tray::TrayMessage;
    use versi_backend::NodeVersion;

    #[test]
    fn context_menu_closes_on_any_user_action_but_survives_background_messages() {
        let mut app = test_app();
        let _ = app.update(Message::ShowContextMenu(MenuTarget::Major(22)));
        assert!(matches!(app.main_state().overlay, Some(Overlay::Menu(_))));

        let _ = app.update(Message::Tick);
        assert!(matches!(app.main_state().overlay, Some(Overlay::Menu(_))));

        let _ = app.update(Message::VersionGroupToggled { major: 22 });
        assert!(app.main_state().overlay.is_none());

        let _ = app.update(Message::ShowContextMenu(MenuTarget::Major(22)));
        let _ = app.update(Message::CloseContextMenu);
        assert!(app.main_state().overlay.is_none());
    }

    #[test]
    fn list_keys_do_nothing_behind_an_open_dialog() {
        let mut app = test_app();
        let selected = NodeVersion::new(22, 2, 0);
        let state = app.main_state_mut();
        state.env.update_versions(vec![
            installed("v22.3.0", false),
            installed("v22.2.0", false),
            installed("v22.1.0", false),
        ]);
        state.selection.move_to(selected);
        let _ = app.update(Message::ShowKeyboardShortcuts);

        for key in [
            Message::SelectPreviousVersion,
            Message::SelectNextVersion,
            Message::ActivateSelectedVersion,
            Message::UninstallSelectedVersion,
        ] {
            let _ = app.update(key.clone());
            assert_eq!(
                app.main_state().selected_version(),
                Some(selected),
                "{key:?}"
            );
            assert_eq!(app.main_state().operation_queue.len(), 0, "{key:?}");
        }
    }

    #[test]
    fn choosing_an_option_in_a_dialog_keeps_it_open() {
        let mut app = test_app();
        let _ = app.update(Message::OpenCleanUp);
        let _ = app.update(Message::CleanUpOlderToggled(false));
        assert!(matches!(
            app.main_state().overlay,
            Some(Overlay::Dialog(Modal::CleanUp {
                older: false,
                end_of_life: true,
            }))
        ));
    }

    #[test]
    fn a_right_click_arriving_after_a_dialog_opened_leaves_only_the_dialog() {
        let mut app = test_app();
        let version = NodeVersion::new(22, 1, 0);
        let _ = app.update(Message::ShowVersionDetail(version));

        let _ = app.update(Message::ShowContextMenu(MenuTarget::Version(version)));
        assert!(matches!(
            app.main_state().overlay,
            Some(Overlay::Dialog(Modal::VersionDetail(v))) if v == version
        ));

        let _ = app.update(Message::Dismiss);
        assert!(app.main_state().overlay.is_none());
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
        assert_eq!(app.main_state().selected_version(), Some(expanded[0]));

        let _ = app.update(Message::SelectPreviousVersion);
        assert_eq!(app.main_state().selected_version(), Some(expanded[0]));

        for _ in 0..10 {
            let _ = app.update(Message::SelectNextVersion);
        }
        assert_eq!(
            app.main_state().selected_version(),
            expanded.last().copied()
        );
    }

    #[test]
    fn an_arrow_key_closes_the_menu_and_still_moves_the_selection() {
        let mut app = test_app();
        app.main_state_mut()
            .env
            .update_versions(vec![installed("v22.1.0", false)]);
        let _ = app.update(Message::ShowContextMenu(MenuTarget::Major(22)));

        let _ = app.update(Message::SelectNextVersion);
        assert!(app.main_state().overlay.is_none());
        assert_eq!(
            app.main_state().selected_version(),
            Some(NodeVersion::new(22, 1, 0))
        );
    }

    #[test]
    fn escape_closes_the_menu_or_dialog_before_anything_else() {
        let mut app = test_app();
        let state = app.main_state_mut();
        state.overlay = Some(Overlay::Dialog(Modal::KeyboardShortcuts));
        state.search_query = "22".to_string();

        let _ = app.update(Message::Dismiss);
        assert!(app.main_state().overlay.is_none());
        assert_eq!(app.main_state().search_query, "22");

        let _ = app.update(Message::ShowContextMenu(MenuTarget::Major(22)));
        let _ = app.update(Message::Dismiss);
        assert!(app.main_state().overlay.is_none());
        assert_eq!(app.main_state().search_query, "22");
    }

    #[test]
    fn a_failure_reported_while_the_window_is_hidden_can_still_be_read_once_it_shows() {
        let mut app = test_app();
        app.main_state_mut()
            .report_error("Could not install".to_string());
        app.window = WindowState::Hidden(iced::window::Id::unique());
        app.main_state_mut().notices[0].age_by(NOTICE_LIFETIME);

        let _ = app.update(Message::Tick);
        let _ = app.update(Message::TrayEvent(TrayMessage::ShowWindow));
        let _ = app.update(Message::Tick);
        assert_eq!(app.main_state().notices.len(), 1);

        app.main_state_mut().notices[0].age_by(NOTICE_LIFETIME);
        let _ = app.update(Message::Tick);
        assert!(app.main_state().notices.is_empty());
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
    fn a_failed_periodic_check_is_not_repeated_on_the_next_tick() {
        let mut app = test_app();
        let failed = || AppError::operation_failed("test", "offline".to_string());
        let loading = |app: &Versi| {
            let state = app.main_state();
            let advisories = state.available_versions.fetch(RemoteKind::Advisories);
            (app.app_update_check.is_loading(), advisories.is_loading())
        };

        let _ = app.update(Message::Tick);
        assert_eq!(loading(&app), (true, true));

        let _ = app.update(Message::AppUpdateChecked {
            request_seq: 1,
            result: Box::new(Err(failed())),
        });
        let _ = app.update(Message::RemoteFetched {
            kind: RemoteKind::Advisories,
            request_seq: 1,
            result: Box::new(Err(failed())),
        });
        let _ = app.update(Message::Tick);
        assert_eq!(loading(&app), (false, false));
    }

    #[test]
    fn ticks_check_for_updates_only_while_checks_are_on_and_turning_them_on_checks_at_once() {
        let mut app = test_app();
        let _ = app.update(Message::Tick);
        assert!(app.app_update_check.is_loading());

        let off = Message::AppUpdateBehaviorChanged(AppUpdateBehavior::DoNotCheck);
        let _ = app.update(off);
        let _ = app.update(Message::Tick);
        assert!(!app.app_update_check.is_loading());

        let on = Message::AppUpdateBehaviorChanged(AppUpdateBehavior::default());
        let _ = app.update(on);
        assert!(app.app_update_check.is_loading());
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
        assert!(app.main_state().overlay.is_none());

        let _ = app.update(Message::SelectVersion(version));
        assert!(matches!(
            app.main_state().overlay,
            Some(Overlay::Dialog(Modal::VersionDetail(v))) if v == version
        ));
    }

    #[test]
    fn a_slow_second_click_only_starts_a_new_double_click() {
        let mut app = test_app();
        let version = NodeVersion::new(22, 1, 0);
        let at = Instant::now()
            .checked_sub(Duration::from_millis(400))
            .expect("the clock should be past 400 ms");
        app.main_state_mut().selection = Selection::Clicked { version, at };

        let _ = app.update(Message::SelectVersion(version));
        assert!(app.main_state().overlay.is_none());

        let _ = app.update(Message::SelectVersion(version));
        assert!(app.main_state().overlay.is_some());
    }

    #[test]
    fn quick_clicks_on_two_rows_do_not_open_details() {
        let mut app = test_app();
        let _ = app.update(Message::SelectVersion(NodeVersion::new(22, 2, 0)));
        let _ = app.update(Message::SelectVersion(NodeVersion::new(22, 1, 0)));
        assert!(app.main_state().overlay.is_none());
    }

    #[test]
    fn a_click_right_after_closing_the_details_does_not_reopen_them() {
        let mut app = test_app();
        let version = NodeVersion::new(22, 1, 0);
        let _ = app.update(Message::SelectVersion(version));
        let _ = app.update(Message::SelectVersion(version));
        let _ = app.update(Message::Dismiss);
        assert!(app.main_state().selection.is_on(version));

        let _ = app.update(Message::SelectVersion(version));
        assert!(app.main_state().overlay.is_none());

        let _ = app.update(Message::SelectVersion(version));
        assert!(app.main_state().overlay.is_some());
    }

    #[test]
    fn clicks_with_an_arrow_key_between_them_are_not_a_double_click() {
        let first = NodeVersion::new(22, 2, 0);
        // Down leaves the row, up stays on it.
        for key in [Message::SelectNextVersion, Message::SelectPreviousVersion] {
            let mut app = test_app();
            app.main_state_mut().env.update_versions(vec![
                installed("v22.2.0", false),
                installed("v22.1.0", false),
            ]);

            let _ = app.update(Message::SelectVersion(first));
            let _ = app.update(key);
            let _ = app.update(Message::SelectVersion(first));
            assert!(app.main_state().overlay.is_none());
        }
    }

    #[test]
    fn typing_or_escape_drops_the_selection_even_if_its_row_stays_listed() {
        let version = NodeVersion::new(22, 2, 0);
        for change in [Message::SearchChanged("22.2".to_string()), Message::Dismiss] {
            let mut app = test_app();
            let state = app.main_state_mut();
            state.env.update_versions(vec![installed("v22.2.0", false)]);
            state
                .available_versions
                .store(RemoteData::Versions(vec![remote("v22.2.0", None)]));
            let _ = app.update(Message::SearchChanged("22".to_string()));
            let _ = app.update(Message::SelectNextVersion);
            assert_eq!(app.main_state().selected_version(), Some(version));

            let _ = app.update(change);
            assert_eq!(app.main_state().visible_versions(), [version]);
            assert_eq!(app.main_state().selected_version(), None);
        }
    }

    #[test]
    fn backspace_in_an_empty_search_field_keeps_the_selection() {
        let mut app = test_app();
        let version = NodeVersion::new(22, 2, 0);
        app.main_state_mut()
            .env
            .update_versions(vec![installed("v22.2.0", false)]);
        let _ = app.update(Message::SelectVersion(version));

        // The field reports its text again even though there was nothing to delete.
        let _ = app.update(Message::SearchChanged(String::new()));
        assert_eq!(app.main_state().selected_version(), Some(version));
    }

    #[test]
    fn enter_ignores_a_search_result_once_escape_cleared_the_search() {
        let mut app = test_app();
        app.main_state_mut()
            .available_versions
            .store(RemoteData::Versions(vec![remote("v22.2.0", None)]));
        let version = NodeVersion::new(22, 2, 0);
        let _ = app.update(Message::SearchChanged("22".to_string()));
        let _ = app.update(Message::SelectNextVersion);

        let _ = app.update(Message::Dismiss);
        assert_eq!(app.main_state().visible_versions(), []);

        let _ = app.update(Message::ActivateSelectedVersion);
        let queue = &app.main_state().operation_queue;
        assert!(queue.active_operation_for(version).is_none());
    }

    #[test]
    fn delete_spares_a_version_in_a_collapsed_group_until_it_is_expanded_again() {
        let mut app = test_app();
        app.main_state_mut().env.update_versions(vec![
            installed("v22.2.0", true),
            installed("v20.1.0", false),
        ]);
        let version = NodeVersion::new(20, 1, 0);
        let _ = app.update(Message::SelectVersion(version));

        let _ = app.update(Message::VersionGroupToggled { major: 20 });
        let _ = app.update(Message::UninstallSelectedVersion);
        assert_eq!(app.main_state().operation_queue.len(), 0);

        let _ = app.update(Message::VersionGroupToggled { major: 20 });
        let _ = app.update(Message::UninstallSelectedVersion);
        let queue = &app.main_state().operation_queue;
        assert_eq!(
            queue.active_operation_for(version),
            Some(Operation::Uninstall { version })
        );
    }

    #[test]
    fn enter_ignores_a_search_result_that_a_filter_hides() {
        let mut app = test_app();
        app.main_state_mut()
            .available_versions
            .store(RemoteData::Versions(vec![remote("v22.2.0", None)]));
        let _ = app.update(Message::SearchChanged("22".to_string()));
        let _ = app.update(Message::SelectNextVersion);

        let _ = app.update(Message::LtsOnlyToggled(true));
        let _ = app.update(Message::ActivateSelectedVersion);
        assert_eq!(app.main_state().operation_queue.len(), 0);
    }

    #[test]
    fn enter_does_not_reinstall_the_version_that_delete_removed() {
        let mut app = test_app();
        app.main_state_mut().env.update_versions(vec![
            installed("v22.2.0", true),
            installed("v20.1.0", false),
        ]);
        let version = NodeVersion::new(20, 1, 0);
        let _ = app.update(Message::SelectVersion(version));
        let _ = app.update(Message::UninstallSelectedVersion);
        let _ = app.update(Message::OperationComplete {
            operation: Operation::Uninstall { version },
            result: Ok(()),
        });
        let _ = app.update(Message::EnvironmentLoaded {
            request_seq: 1,
            result: Ok(vec![installed("v22.2.0", true)]),
        });
        assert_eq!(app.main_state().env.installed_versions.len(), 1);

        let _ = app.update(Message::ActivateSelectedVersion);
        assert_eq!(app.main_state().operation_queue.len(), 0);
    }

    #[test]
    fn search_results_can_be_installed_with_the_keyboard_after_a_failed_reload() {
        let mut app = test_app();
        app.main_state_mut()
            .available_versions
            .store(RemoteData::Versions(vec![remote("v22.2.0", None)]));
        let _ = app.update(Message::RefreshEnvironment);
        let _ = app.update(Message::EnvironmentLoaded {
            request_seq: 1,
            result: Err(AppError::environment_load_failed("boom".to_string())),
        });
        assert!(app.main_state().env.load.error().is_some());

        let _ = app.update(Message::SearchChanged("22".to_string()));
        let _ = app.update(Message::SelectNextVersion);
        let _ = app.update(Message::ActivateSelectedVersion);
        let version = NodeVersion::new(22, 2, 0);
        let queue = &app.main_state().operation_queue;
        assert_eq!(
            queue.active_operation_for(version),
            Some(Operation::Install { version })
        );
    }

    #[test]
    fn delete_does_nothing_while_a_failed_reload_replaces_the_list() {
        let mut app = test_app();
        app.main_state_mut()
            .env
            .update_versions(vec![installed("v20.1.0", false)]);
        let _ = app.update(Message::SelectVersion(NodeVersion::new(20, 1, 0)));
        let _ = app.update(Message::RefreshEnvironment);
        let _ = app.update(Message::EnvironmentLoaded {
            request_seq: 1,
            result: Err(AppError::environment_load_failed("boom".to_string())),
        });
        assert!(app.main_state().env.load.error().is_some());

        let _ = app.update(Message::UninstallSelectedVersion);
        assert_eq!(app.main_state().operation_queue.len(), 0);
    }
}
