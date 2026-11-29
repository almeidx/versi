//! Shell configuration detection, setup, and flag updates.

use iced::Task;
use versi_backend::BackendDetection;
use versi_shell::{
    ShellConfig, ShellInitOptions, ShellType, VerificationResult, detect_shells,
    get_or_create_config_path, verify_shell_config,
};

use crate::error::AppError;
use crate::message::Message;
use crate::settings::ShellOptions;
use crate::state::{AppState, ShellSetupStatus, ShellVerificationStatus};

use super::Versi;

impl Versi {
    pub(super) fn handle_check_shell_setup(&mut self) -> Task<Message> {
        let provider = self.active_provider();

        Task::perform(
            async move {
                let mut results = Vec::new();
                for shell in detect_shells() {
                    let result = verify_shell_config(
                        shell.shell_type,
                        provider.shell_config_marker(),
                        provider.name(),
                    )
                    .await;
                    results.push((shell.shell_type, result));
                }
                results
            },
            Message::ShellSetupChecked,
        )
    }

    /// Whether the active backend has an init line for `shell_type` at all.
    pub(super) fn can_configure_shell(&self, shell_type: ShellType) -> bool {
        self.active_provider()
            .create_manager(&BackendDetection::default())
            .shell_init_command(shell_type.shell_arg(), &ShellInitOptions::default())
            .is_some()
    }

    pub(super) fn handle_shell_setup_checked(
        &mut self,
        results: Vec<(ShellType, VerificationResult)>,
    ) {
        let unsupported: Vec<ShellType> = results
            .iter()
            .map(|(shell_type, _)| *shell_type)
            .filter(|shell_type| !self.can_configure_shell(*shell_type))
            .collect();
        let AppState::Main(state) = &mut self.state else {
            return;
        };
        let mut detected_options = None;

        state.settings_state.checking_shells = false;
        state.settings_state.shell_statuses = results
            .into_iter()
            .map(|(shell_type, result)| {
                let status = match result {
                    VerificationResult::Configured(options) => {
                        detected_options.get_or_insert(options);
                        ShellVerificationStatus::Configured
                    }
                    VerificationResult::NotConfigured if unsupported.contains(&shell_type) => {
                        ShellVerificationStatus::Unsupported
                    }
                    VerificationResult::NotConfigured => ShellVerificationStatus::NotConfigured,
                    VerificationResult::ConfigFileNotFound => ShellVerificationStatus::NoConfigFile,
                    VerificationResult::FunctionalButNotInConfig => {
                        ShellVerificationStatus::FunctionalButNotInConfig
                    }
                    VerificationResult::Error(error) => {
                        log::warn!("Failed to read {} config: {error}", shell_type.name());
                        ShellVerificationStatus::Error
                    }
                };
                ShellSetupStatus {
                    shell_name: shell_type.name().to_string(),
                    shell_type,
                    status,
                    configuring: false,
                }
            })
            .collect();

        // The first configured shell is the source of truth for the toggles.
        if let Some(options) = detected_options {
            *self.settings.shell_options_for_mut(state.backend_name) = ShellOptions {
                use_on_cd: options.use_on_cd,
                resolve_engines: options.resolve_engines,
                corepack_enabled: options.corepack_enabled,
            };
        }
    }

    pub(super) fn handle_configure_shell(&mut self, shell_type: ShellType) -> Task<Message> {
        if let Some(shell) = self.shell_status_mut(shell_type) {
            shell.configuring = true;
        }
        self.configure_shell_task(shell_type, move |result| {
            Message::ShellConfigured(shell_type, result)
        })
    }

    pub(super) fn handle_shell_configured(
        &mut self,
        shell_type: ShellType,
        result: &Result<(), AppError>,
    ) {
        if let Err(error) = result {
            log::error!("{error}");
        }
        if let Some(shell) = self.shell_status_mut(shell_type) {
            shell.configuring = false;
            shell.status = if result.is_ok() {
                ShellVerificationStatus::Configured
            } else {
                ShellVerificationStatus::Error
            };
        }
    }

    /// Rewrite the init flags in every already-configured shell to match the
    /// active backend's saved options.
    pub(super) fn update_shell_flags(&self) -> Task<Message> {
        let provider = self.active_provider();
        let options = self.shell_init_options();

        Task::perform(
            async move {
                for shell in detect_shells() {
                    if let Some(config_path) = shell.config_file
                        && let Ok(mut config) = ShellConfig::load(config_path)
                        && let Err(error) =
                            config.update_flags(provider.shell_config_marker(), &options)
                    {
                        log::error!(
                            "Failed to update {} shell flags: {error}",
                            shell.shell_type.name()
                        );
                    }
                }
            },
            |()| Message::ShellFlagsUpdated,
        )
    }

    /// Add the active backend's init line to the shell's config file, or
    /// update its flags if the line is already there.
    pub(super) fn configure_shell_task(
        &self,
        shell_type: ShellType,
        on_done: impl FnOnce(Result<(), AppError>) -> Message + Send + 'static,
    ) -> Task<Message> {
        let provider = self.active_provider();
        let options = self.shell_init_options();

        Task::perform(
            async move {
                let shell = shell_type.name();
                let config_path = get_or_create_config_path(shell_type)
                    .ok_or(AppError::ShellConfigPathNotFound { shell })?;
                let mut config = ShellConfig::load(config_path).map_err(|error| {
                    AppError::ShellConfigFailed {
                        shell,
                        action: "load config",
                        details: error.into(),
                    }
                })?;

                let init_command = provider
                    .create_manager(&BackendDetection::default())
                    .shell_init_command(shell_type.shell_arg(), &options);
                let configured = config
                    .configure(
                        provider.shell_config_marker(),
                        &options,
                        provider.display_name(),
                        init_command.as_deref(),
                    )
                    .map_err(|error| AppError::ShellConfigFailed {
                        shell,
                        action: "write config",
                        details: error.into(),
                    })?;

                if configured {
                    Ok(())
                } else {
                    Err(AppError::ShellNotSupported { shell })
                }
            },
            on_done,
        )
    }

    /// The saved options, limited to the flags the active backend has: a flag
    /// it does not know must never be written next to its marker.
    fn shell_init_options(&self) -> ShellInitOptions {
        let options = self.settings.shell_options_for(self.active_backend_kind());
        let capabilities = self
            .active_provider()
            .create_manager(&BackendDetection::default())
            .capabilities();
        ShellInitOptions {
            use_on_cd: options.use_on_cd && capabilities.supports_auto_switch,
            resolve_engines: options.resolve_engines && capabilities.supports_resolve_engines,
            corepack_enabled: options.corepack_enabled && capabilities.supports_corepack,
        }
    }

    fn shell_status_mut(&mut self, shell_type: ShellType) -> Option<&mut ShellSetupStatus> {
        let AppState::Main(state) = &mut self.state else {
            return None;
        };
        state
            .settings_state
            .shell_statuses
            .iter_mut()
            .find(|shell| shell.shell_type == shell_type)
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_app;
    use super::*;

    #[test]
    fn shell_setup_checked_syncs_settings_from_first_configured_shell() {
        let mut app = test_app();
        app.main_state_mut().settings_state.checking_shells = true;

        app.handle_shell_setup_checked(vec![
            (ShellType::Fish, VerificationResult::NotConfigured),
            (
                ShellType::Bash,
                VerificationResult::Configured(ShellInitOptions {
                    use_on_cd: false,
                    resolve_engines: true,
                    corepack_enabled: false,
                }),
            ),
            (
                ShellType::Zsh,
                VerificationResult::Configured(ShellInitOptions {
                    use_on_cd: true,
                    resolve_engines: false,
                    corepack_enabled: true,
                }),
            ),
        ]);

        let options = app.settings.shell_options_for(app.active_backend_kind());
        assert!(!options.use_on_cd);
        assert!(options.resolve_engines);
        assert!(!options.corepack_enabled);

        let shells = &app.main_state().settings_state;
        assert!(!shells.checking_shells);
        assert!(matches!(
            shells.shell_statuses[..],
            [
                ShellSetupStatus {
                    shell_type: ShellType::Fish,
                    status: ShellVerificationStatus::NotConfigured,
                    ..
                },
                ShellSetupStatus {
                    shell_type: ShellType::Bash,
                    status: ShellVerificationStatus::Configured,
                    ..
                },
                ShellSetupStatus {
                    shell_type: ShellType::Zsh,
                    status: ShellVerificationStatus::Configured,
                    ..
                },
            ]
        ));
    }

    #[test]
    fn shell_configured_updates_only_the_matching_shell() {
        let mut app = test_app();
        app.main_state_mut().settings_state.shell_statuses = [ShellType::Bash, ShellType::Zsh]
            .map(|shell_type| ShellSetupStatus {
                shell_name: shell_type.name().to_string(),
                shell_type,
                status: ShellVerificationStatus::NotConfigured,
                configuring: true,
            })
            .into();

        app.handle_shell_configured(ShellType::Zsh, &Ok(()));
        app.handle_shell_configured(ShellType::Fish, &Ok(()));

        assert!(matches!(
            app.main_state().settings_state.shell_statuses[..],
            [
                ShellSetupStatus {
                    status: ShellVerificationStatus::NotConfigured,
                    configuring: true,
                    ..
                },
                ShellSetupStatus {
                    status: ShellVerificationStatus::Configured,
                    configuring: false,
                    ..
                },
            ]
        ));
    }
}
