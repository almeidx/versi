mod handlers;

use std::time::{Duration, Instant};

use iced::Task;

use crate::message::Message;
use crate::state::{AppState, ContextMenu, Modal, Operation, Page};

use super::{Versi, platform};

/// A second click on the selected row within this time opens its details.
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

impl Versi {
    #[allow(clippy::too_many_lines)]
    pub fn update(&mut self, message: Message) -> Task<Message> {
        self.dismiss_context_menu_if_needed(&message);

        match message {
            Message::InitTray => {
                match crate::tray::init_tray(self.settings.tray_behavior) {
                    Ok(()) => self.refresh_tray(),
                    Err(e) => log::warn!("Failed to initialize tray icon: {e}"),
                }
                Task::none()
            }
            Message::Initialized(result) => self.handle_initialized(*result),

            Message::EnvironmentLoaded {
                request_seq,
                result,
            } => self.handle_environment_loaded(request_seq, result),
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
                if let Some(group) = state
                    .env
                    .version_groups
                    .iter_mut()
                    .find(|group| group.major == major)
                {
                    group.is_expanded = !group.is_expanded;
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
            Message::CloseModal => self.with_main(|state| {
                if state.modal.take().is_some() {
                } else if state.page != Page::Versions {
                    state.page = Page::Versions;
                } else {
                    state.search_query.clear();
                }
            }),

            Message::RetryRemoteData => Task::batch([
                self.handle_fetch_remote_versions(),
                self.handle_fetch_release_schedule(),
                self.handle_fetch_version_metadata(),
                self.handle_fetch_security_advisories(),
            ]),
            Message::RemoteVersionsFetched {
                request_seq,
                result,
            } => {
                self.handle_remote_versions_fetched(request_seq, result);
                Task::none()
            }
            Message::ReleaseScheduleFetched {
                request_seq,
                result,
            } => {
                self.handle_release_schedule_fetched(request_seq, *result);
                Task::none()
            }
            Message::VersionMetadataFetched {
                request_seq,
                result,
            } => {
                self.handle_version_metadata_fetched(request_seq, *result);
                Task::none()
            }
            Message::SecurityAdvisoriesFetched {
                request_seq,
                result,
            } => {
                self.handle_security_advisories_fetched(request_seq, *result);
                Task::none()
            }

            Message::StartInstall(version) => self.handle_start_install(version),
            Message::InstallProgress { version, progress } => {
                self.handle_install_progress(version, progress);
                Task::none()
            }
            Message::InstallComplete { version, result } => {
                self.handle_operation_complete(Operation::Install { version }, result)
            }
            Message::RequestUninstall(version) => self.handle_request_uninstall(version),
            Message::UninstallComplete { version, result } => {
                self.handle_operation_complete(Operation::Uninstall { version }, result)
            }
            Message::SetDefault(version) => self.handle_set_default(version),
            Message::DefaultChanged { version, result } => {
                self.handle_operation_complete(Operation::SetDefault { version }, result)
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

            Message::ToastDismiss(id) => self.with_main(|state| state.remove_toast(id)),
            Message::OpenChangelog(version) => {
                open_url_task(format!("https://nodejs.org/en/blog/release/{version}"))
            }
            Message::OpenLink(url) => open_url_task(url),
            Message::CopyToClipboard(text) => iced::clipboard::write(text),

            Message::ThemeChanged(theme) => {
                self.settings.theme = theme;
                self.save_settings_with_log();
                Task::none()
            }
            Message::AppUpdateBehaviorChanged(behavior) => {
                self.handle_app_update_behavior_changed(behavior)
            }
            Message::PreferredBackendChanged(kind) => self.handle_preferred_backend_changed(kind),
            Message::TrayBehaviorChanged(behavior) => self.handle_tray_behavior_changed(behavior),
            Message::StartMinimizedToggled(value) => {
                self.settings.start_minimized = value;
                self.save_settings_with_log();
                Task::none()
            }
            Message::LaunchAtLoginToggled(value) => {
                self.settings.launch_at_login = value;
                if let Err(e) = platform::set_launch_at_login(value) {
                    log::error!("Failed to set launch at login: {e}");
                }
                self.save_settings_with_log();
                Task::none()
            }
            Message::ShellOptionUseOnCdToggled(value) => {
                self.update_active_shell_options(|options| options.use_on_cd = value)
            }
            Message::ShellOptionResolveEnginesToggled(value) => {
                self.update_active_shell_options(|options| options.resolve_engines = value)
            }
            Message::ShellOptionCorepackEnabledToggled(value) => {
                self.update_active_shell_options(|options| options.corepack_enabled = value)
            }
            Message::ShellSetupChecked(results) => {
                self.handle_shell_setup_checked(results);
                Task::none()
            }
            Message::ConfigureShell(shell_type) => self.handle_configure_shell(shell_type),
            Message::ShellConfigured(shell_type, result) => {
                self.handle_shell_configured(shell_type, &result);
                Task::none()
            }
            Message::DebugLoggingToggled(value) => {
                self.settings.debug_logging = value;
                self.save_settings_with_log();
                crate::logging::set_logging_enabled(value);
                Task::none()
            }
            Message::ClearLogFile => Self::clear_log_file(),
            Message::LogFileCleared => {
                self.with_main(|state| state.settings_state.log_file_size = Some(0))
            }
            Message::RevealLogFile => Self::reveal_log_file(),
            Message::RevealSettingsFile => self.reveal_settings_file(),
            Message::LogFileStatsLoaded(size) => {
                self.with_main(|state| state.settings_state.log_file_size = size)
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
            Message::OnboardingInstallBackend => self.handle_onboarding_install_backend(),
            Message::OnboardingConfirmInstallBackend => {
                self.handle_onboarding_confirm_install_backend()
            }
            Message::OnboardingCancelInstallBackend => {
                self.handle_onboarding_cancel_install_backend();
                Task::none()
            }
            Message::OnboardingBackendInstallResult(result) => {
                self.handle_onboarding_backend_install_result(result)
            }
            Message::OnboardingConfigureShell(shell_type) => {
                self.handle_onboarding_configure_shell(shell_type)
            }
            Message::OnboardingShellConfigResult(result) => {
                self.handle_onboarding_shell_config_result(&result);
                Task::none()
            }
            Message::OnboardingComplete => self.handle_onboarding_complete(),

            Message::AnimationTick => self.handle_animation_tick(),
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
            Message::NoOp | Message::ShellFlagsUpdated | Message::WindowEvent(_) => Task::none(),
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

            Message::AppUpdateChecked(result) => self.handle_app_update_checked(*result),
            Message::OpenAppUpdate => self.open_app_update_url(),
            Message::StartAppUpdate => self.handle_start_app_update(),
            Message::AppUpdateProgress { downloaded, total } => {
                self.handle_app_update_progress(downloaded, total);
                Task::none()
            }
            Message::AppUpdateExtracting => {
                self.handle_app_update_extracting();
                Task::none()
            }
            Message::AppUpdateApplying => {
                self.handle_app_update_applying();
                Task::none()
            }
            Message::AppUpdateComplete(result) => {
                self.handle_app_update_complete(*result);
                Task::none()
            }
            Message::RestartApp => self.handle_restart_app(),
            Message::BackendUpdateChecked(result) => {
                self.handle_backend_update_checked(*result);
                Task::none()
            }
            Message::OpenBackendUpdate => self.open_backend_update_url(),
        }
    }

    /// Runs `change` on the main state, if that is the current state.
    fn with_main(&mut self, change: impl FnOnce(&mut crate::state::MainState)) -> Task<Message> {
        if let AppState::Main(state) = &mut self.state {
            change(state);
        }
        Task::none()
    }

    fn dismiss_context_menu_if_needed(&mut self, message: &Message) {
        let keeps_menu = matches!(
            message,
            Message::NoOp
                | Message::Tick
                | Message::AnimationTick
                | Message::CursorMoved(_)
                | Message::InstallProgress { .. }
                | Message::WindowEvent(_)
                | Message::SystemThemeChanged(_)
                | Message::ShowContextMenu(_)
        );
        if !keeps_menu && let AppState::Main(state) = &mut self.state {
            state.context_menu = None;
        }
    }

    pub(super) fn navigate(&mut self, page: Page) -> Task<Message> {
        let AppState::Main(state) = &mut self.state else {
            return Task::none();
        };
        state.page = page;
        if page != Page::Settings {
            return Task::none();
        }
        state.settings_state.checking_shells = true;
        Task::batch([
            self.handle_check_shell_setup(),
            Task::perform(
                async {
                    let log_path = versi_core::AppPaths::new().ok()?.log_file();
                    std::fs::metadata(&log_path).ok().map(|m| m.len())
                },
                Message::LogFileStatsLoaded,
            ),
        ])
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
}

pub(super) fn open_url_task(url: String) -> Task<Message> {
    if !url.starts_with("https://") {
        log::warn!("Blocked open request for non-HTTPS URL: {url}");
        return Task::none();
    }
    Task::perform(
        async move {
            let _ = open::that(&url);
        },
        |()| Message::NoOp,
    )
}

#[cfg(test)]
mod tests {
    use super::super::test_app;
    use super::*;
    use crate::state::MenuTarget;
    use crate::test_fixtures::installed;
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
    fn escape_closes_the_dialog_before_anything_else() {
        let mut app = test_app();
        let state = app.main_state_mut();
        state.modal = Some(Modal::KeyboardShortcuts);
        state.search_query = "22".to_string();

        let _ = app.update(Message::CloseModal);
        assert!(app.main_state().modal.is_none());
        assert_eq!(app.main_state().search_query, "22");

        let _ = app.update(Message::CloseModal);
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
