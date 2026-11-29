mod async_helpers;
mod auto_update;
mod environment;
mod init;
mod onboarding;
mod operations;
mod platform;
mod settings_save;
mod shell;
mod tray_handlers;
mod update;
mod versions;
mod window;

use std::collections::HashMap;
#[cfg(test)]
use std::path::PathBuf;
use std::sync::Arc;

use iced::{Element, Subscription, Task, Theme};

use versi_backend::BackendProvider;

use crate::backend_kind::BackendKind;
use crate::message::Message;
use crate::settings::{AppSettings, ThemeSetting, TrayBehavior};
use crate::state::{AppState, Page};
#[cfg(test)]
use crate::state::{MainState, OnboardingState};
use crate::tray;
use crate::views;
#[cfg(test)]
use versi_backend::BackendDetection;

#[cfg(target_os = "linux")]
const TICK_INTERVAL_FAST_MS: u64 = 100;
const TICK_INTERVAL_DEFAULT_MS: u64 = 1000;
const HTTP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

#[cfg(target_os = "macos")]
fn cmd_pressed(modifiers: iced::keyboard::Modifiers) -> bool {
    modifiers.command()
}

#[cfg(not(target_os = "macos"))]
fn cmd_pressed(modifiers: iced::keyboard::Modifiers) -> bool {
    modifiers.control()
}

/// `captured` is whether a focused widget (the search field) already used the key press.
fn map_key_press_to_message(
    key: &iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
    captured: bool,
) -> Option<Message> {
    use iced::keyboard::Key;
    use iced::keyboard::key::Named;

    if cmd_pressed(modifiers) {
        let Key::Character(character) = key else {
            return None;
        };
        return match character.to_ascii_lowercase().as_str() {
            "k" | "f" => Some(Message::FocusSearch),
            "r" => Some(Message::RefreshEnvironment),
            "u" => Some(Message::OpenUpdateAll),
            "w" => Some(Message::CloseWindow),
            "," => Some(Message::Navigate(Page::Settings)),
            _ => None,
        };
    }

    match key {
        Key::Named(Named::Escape) => Some(Message::CloseModal),
        Key::Named(Named::ArrowUp) => Some(Message::SelectPreviousVersion),
        Key::Named(Named::ArrowDown) => Some(Message::SelectNextVersion),
        // The search field submits Enter itself; text fields own Delete and typed characters.
        _ if captured => None,
        Key::Named(Named::Enter) => Some(Message::ActivateSelectedVersion),
        Key::Named(Named::Delete) => Some(Message::UninstallSelectedVersion),
        Key::Character(character) if character.as_str() == "?" => {
            Some(Message::ShowKeyboardShortcuts)
        }
        _ => None,
    }
}

fn keyboard_subscription() -> Subscription<Message> {
    iced::event::listen_with(|event, status, _id| {
        if let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, .. }) =
            event
        {
            map_key_press_to_message(&key, modifiers, status == iced::event::Status::Captured)
        } else {
            None
        }
    })
}

fn window_events_subscription() -> Subscription<Message> {
    iced::event::listen_with(|event, _status, _id| {
        if let iced::Event::Window(window_event) = event {
            Some(Message::WindowEvent(window_event))
        } else {
            None
        }
    })
}

pub struct Versi {
    pub(crate) state: AppState,
    pub(crate) settings: AppSettings,
    pub(crate) window_id: Option<iced::window::Id>,
    pub(crate) pending_minimize: bool,
    pub(crate) pending_show: bool,
    pub(crate) window_visible: bool,
    pub(crate) window_size: Option<iced::Size>,
    pub(crate) window_position: Option<iced::Point>,
    pub(crate) http_client: reqwest::Client,
    pub(crate) providers: HashMap<BackendKind, Arc<dyn BackendProvider>>,
    pub(crate) provider: Arc<dyn BackendProvider>,
    pub(crate) system_theme_mode: iced::theme::Mode,
}

impl Versi {
    pub fn new(settings: AppSettings) -> (Self, Task<Message>) {
        let should_minimize = settings.start_minimized
            && settings.tray_behavior != TrayBehavior::Disabled
            && tray::is_tray_active();

        let http_client = match reqwest::Client::builder()
            .timeout(HTTP_TIMEOUT)
            .user_agent(versi_core::http::USER_AGENT)
            .build()
        {
            Ok(client) => client,
            Err(error) => {
                log::error!(
                    "Failed to build HTTP client: {error}. Falling back to default client settings."
                );
                reqwest::Client::new()
            }
        };

        let fnm_provider: Arc<dyn BackendProvider> = Arc::new(versi_fnm::FnmProvider);
        let nvm_provider: Arc<dyn BackendProvider> = Arc::new(versi_nvm::NvmProvider);

        let mut providers: HashMap<BackendKind, Arc<dyn BackendProvider>> = HashMap::new();
        providers.insert(BackendKind::Fnm, fnm_provider.clone());
        providers.insert(BackendKind::Nvm, nvm_provider);
        providers.insert(BackendKind::Pnpm, Arc::new(versi_pnpm::PnpmProvider));

        let preferred = settings.preferred_backend.unwrap_or(BackendKind::DEFAULT);
        let active_provider = providers.get(&preferred).cloned().unwrap_or(fnm_provider);

        let app = Self {
            state: AppState::Loading,
            settings,
            window_id: None,
            pending_minimize: should_minimize,
            pending_show: false,
            window_visible: !should_minimize,
            window_size: None,
            window_position: None,
            http_client,
            providers,
            provider: active_provider,
            system_theme_mode: iced::theme::Mode::None,
        };

        let init_task = app.build_init_task();
        let theme_task = iced::system::theme().map(Message::SystemThemeChanged);
        let tray_task = Task::done(Message::InitTray);

        (app, Task::batch([init_task, theme_task, tray_task]))
    }

    pub fn title(&self) -> String {
        match &self.state {
            AppState::Loading => "Versi".to_string(),
            AppState::Onboarding(_) => "Versi - Setup".to_string(),
            AppState::Main(state) => {
                if let Some(v) = &state.env.default_version {
                    format!("Versi - Node {v}")
                } else {
                    "Versi".to_string()
                }
            }
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        match &self.state {
            AppState::Loading => views::loading(),
            AppState::Onboarding(state) => {
                let backend = state.selected_backend.unwrap_or(self.active_backend_kind());
                views::onboarding::view(state, backend)
            }
            AppState::Main(state) => views::main(state, &self.settings),
        }
    }

    pub fn theme(&self) -> Theme {
        let dark = match self.settings.theme {
            ThemeSetting::System => self.system_theme_mode == iced::theme::Mode::Dark,
            ThemeSetting::Light => false,
            ThemeSetting::Dark => true,
        };
        if dark {
            crate::theme::dark()
        } else {
            crate::theme::light()
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let tick_ms = {
            #[cfg(target_os = "linux")]
            {
                if tray::is_tray_active() {
                    TICK_INTERVAL_FAST_MS
                } else {
                    TICK_INTERVAL_DEFAULT_MS
                }
            }
            #[cfg(not(target_os = "linux"))]
            {
                TICK_INTERVAL_DEFAULT_MS
            }
        };
        let tick =
            iced::time::every(std::time::Duration::from_millis(tick_ms)).map(|_| Message::Tick);

        let keyboard = keyboard_subscription();
        let window_events = window_events_subscription();

        let tray_sub =
            if self.settings.tray_behavior != TrayBehavior::Disabled && tray::is_tray_active() {
                tray::tray_subscription()
            } else {
                Subscription::none()
            };

        let window_open_sub = iced::window::open_events().map(Message::WindowOpened);

        let animation_tick = if self.is_refresh_animating() {
            iced::time::every(std::time::Duration::from_millis(16)).map(|_| Message::AnimationTick)
        } else {
            Subscription::none()
        };

        let theme_changes = iced::system::theme_changes().map(Message::SystemThemeChanged);

        Subscription::batch([
            tick,
            keyboard,
            window_events,
            tray_sub,
            window_open_sub,
            animation_tick,
            theme_changes,
        ])
    }

    fn is_refresh_animating(&self) -> bool {
        if let AppState::Main(state) = &self.state {
            state.refresh_rotation != 0.0
        } else {
            false
        }
    }

    fn handle_preferred_backend_changed(&mut self, name: BackendKind) -> Task<Message> {
        self.settings.preferred_backend = Some(name);
        self.save_settings_with_log();

        if let AppState::Main(state) = &mut self.state {
            let is_detected = state.detected_backends.contains(&name);
            if is_detected && state.backend_name != name {
                if let Some(provider) = self.providers.get(&name) {
                    self.provider = provider.clone();
                }
                self.state = AppState::Loading;
                return self.build_init_task();
            }
        }

        Task::none()
    }

    pub(crate) fn all_providers(&self) -> Vec<Arc<dyn BackendProvider>> {
        self.providers.values().cloned().collect()
    }

    pub(crate) fn provider_for_kind(&self, kind: BackendKind) -> Arc<dyn BackendProvider> {
        self.providers
            .get(&kind)
            .cloned()
            .unwrap_or_else(|| self.provider.clone())
    }

    pub(crate) fn active_provider(&self) -> Arc<dyn BackendProvider> {
        if let AppState::Main(state) = &self.state {
            self.provider_for_kind(state.backend_name)
        } else {
            self.provider.clone()
        }
    }

    pub(crate) fn active_backend_kind(&self) -> BackendKind {
        if let AppState::Main(state) = &self.state {
            state.backend_name
        } else {
            BackendKind::from_name(self.provider.name()).unwrap_or(BackendKind::DEFAULT)
        }
    }

    fn build_init_task(&self) -> Task<Message> {
        Task::perform(
            init::initialize(self.all_providers(), self.settings.preferred_backend),
            |result| Message::Initialized(Box::new(result)),
        )
    }
}

#[cfg(test)]
fn test_app() -> Versi {
    let fnm_provider: Arc<dyn BackendProvider> = Arc::new(versi_fnm::FnmProvider);
    let nvm_provider: Arc<dyn BackendProvider> = Arc::new(versi_nvm::NvmProvider);

    let mut providers: HashMap<BackendKind, Arc<dyn BackendProvider>> = HashMap::new();
    providers.insert(BackendKind::Fnm, fnm_provider.clone());
    providers.insert(BackendKind::Nvm, nvm_provider);
    providers.insert(BackendKind::Pnpm, Arc::new(versi_pnpm::PnpmProvider));

    let detection = BackendDetection {
        path: Some(PathBuf::from("fnm")),
        version: None,
        data_dir: None,
    };
    let backend = fnm_provider.create_manager(&detection);
    let main_state = MainState::new(backend, BackendKind::Fnm, detection);

    Versi {
        state: AppState::Main(Box::new(main_state)),
        settings: AppSettings::default(),
        window_id: None,
        pending_minimize: false,
        pending_show: false,
        window_visible: true,
        window_size: None,
        window_position: None,
        http_client: reqwest::Client::new(),
        providers,
        provider: fnm_provider,
        system_theme_mode: iced::theme::Mode::None,
    }
}

#[cfg(test)]
impl Versi {
    fn main_state(&self) -> &MainState {
        match &self.state {
            AppState::Main(state) => state,
            other => panic!("expected Main state, got {other:?}"),
        }
    }

    fn main_state_mut(&mut self) -> &mut MainState {
        match &mut self.state {
            AppState::Main(state) => state,
            other => panic!("expected Main state, got {other:?}"),
        }
    }

    fn onboarding_state(&self) -> &OnboardingState {
        match &self.state {
            AppState::Onboarding(state) => state,
            other => panic!("expected Onboarding state, got {other:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use iced::keyboard::key::Named;
    use iced::keyboard::{Key, Modifiers};

    use super::{map_key_press_to_message, test_app};
    use crate::error::AppError;
    use crate::message::Message;
    use crate::test_fixtures::installed;

    #[test]
    fn keys_typed_into_the_search_field_do_not_trigger_list_actions() {
        let none = Modifiers::empty();
        for key in [
            Key::Named(Named::Enter),
            Key::Named(Named::Delete),
            Key::Character("?".into()),
        ] {
            assert!(map_key_press_to_message(&key, none, false).is_some());
            assert!(map_key_press_to_message(&key, none, true).is_none());
        }

        assert!(matches!(
            map_key_press_to_message(&Key::Named(Named::ArrowDown), none, true),
            Some(Message::SelectNextVersion)
        ));
        assert!(matches!(
            map_key_press_to_message(&Key::Named(Named::Escape), none, true),
            Some(Message::CloseModal)
        ));
    }

    #[test]
    fn stale_installed_versions_response_is_ignored() {
        let mut app = test_app();
        let (stale_seq, _) = app.main_state_mut().env.prepare_load();
        let (current_seq, _) = app.main_state_mut().env.prepare_load();

        let _ = app.update(Message::EnvironmentLoaded {
            request_seq: stale_seq,
            result: Ok(vec![installed("v20.11.0", true)]),
        });
        assert!(app.main_state().env.installed_versions.is_empty());
        assert!(app.main_state().env.loading);

        let _ = app.update(Message::EnvironmentLoaded {
            request_seq: current_seq,
            result: Err(AppError::environment_load_failed("boom")),
        });
        assert!(app.main_state().env.error.is_some());
        assert!(!app.main_state().env.loading);

        let (retry_seq, _) = app.main_state_mut().env.prepare_load();
        let _ = app.update(Message::EnvironmentLoaded {
            request_seq: retry_seq,
            result: Ok(vec![installed("v20.11.0", true)]),
        });
        assert!(app.main_state().env.error.is_none());
        assert_eq!(app.main_state().env.installed_versions.len(), 1);
    }
}
