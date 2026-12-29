mod async_helpers;
mod auto_update;
#[cfg(test)]
mod combined_tests;
mod environment;
mod init;
mod onboarding;
mod operations;
pub(crate) mod platform;
mod settings;
mod shell;
mod tray_handlers;
mod update;
mod versions;
mod window;

use std::time::Duration;

use iced::{Element, Subscription, Task, Theme};
use versi_core::AppPaths;
use versi_core::auto_update::AutoUpdateError;

use crate::backend_kind::BackendKind;
use crate::cache::CacheSnapshot;
use crate::message::Message;
use crate::plan;
use crate::saver::BackgroundSaver;
use crate::settings::{AppSettings, ThemeSetting};
use crate::shortcuts;
use crate::state::{AppState, AppUpdateState, FetchState, ShellWriter, WindowState};
use crate::tray;
use crate::views;

const TICK: Duration = Duration::from_secs(1);
const ANIMATION_TICK: Duration = Duration::from_millis(16);
/// How long connecting, or waiting for the next part of a response, may take. The overall
/// limit of a request is its caller's.
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);

pub struct Versi {
    state: AppState,
    /// Kept out of `state`, which a backend switch replaces while an update may be running.
    app_update: AppUpdateState,
    app_update_check: FetchState,
    settings: AppSettings,
    paths: AppPaths,
    settings_saver: BackgroundSaver<AppSettings>,
    cache_saver: BackgroundSaver<CacheSnapshot>,
    /// Outlives the state of a backend: a write goes on when the backend is switched, and the
    /// next one may be to the same file.
    shell_writer: ShellWriter,
    /// Shows or clears the "updates available" badge on the app's launcher icon.
    set_update_badge: fn(bool),
    /// Launches the installed update beside this process.
    restart_app: fn() -> Result<(), AutoUpdateError>,
    http_client: reqwest::Client,
    /// The look-up for a tray host, which has to find one before the icon is created.
    tray_host_check: FetchState,
    window: WindowState,
    /// Whether the window system can hide a window; where it cannot, hiding closes it.
    can_hide_window: bool,
    /// Where the window is, or was when it closed; the next one opens there.
    window_size: Option<iced::Size>,
    window_position: Option<iced::Point>,
    window_maximized: bool,
    system_theme_mode: iced::theme::Mode,
}

impl Versi {
    pub fn new(
        settings: AppSettings,
        paths: AppPaths,
        can_hide_window: bool,
    ) -> (Self, Task<Message>) {
        let http_client = reqwest::Client::builder()
            .connect_timeout(HTTP_TIMEOUT)
            .read_timeout(HTTP_TIMEOUT)
            .user_agent(versi_core::http::USER_AGENT)
            .build()
            .expect("the HTTP client configuration is static and valid");

        let settings_file = paths.settings_file();
        let settings_saver = BackgroundSaver::new(move |settings: &AppSettings| {
            if let Err(error) = settings.save(&settings_file) {
                log::error!("Failed to save settings: {error}");
            }
        });
        let cache_file = paths.version_cache_file();
        let cache_saver = BackgroundSaver::new(move |snapshot: &CacheSnapshot| {
            if let Err(error) = snapshot.save(&cache_file) {
                log::warn!("Failed to save version cache: {error}");
            }
        });

        let cache_dir = paths.cache_dir.clone();
        let cleanup_task = Task::future(async move {
            versi_core::auto_update::cleanup_leftovers(&cache_dir);
        })
        .discard();

        let geometry = settings
            .window_geometry
            .as_ref()
            .filter(|geometry| geometry.is_likely_visible());
        let window_size = geometry.map(|geometry| iced::Size::new(geometry.width, geometry.height));
        let window_position = geometry.map(|geometry| iced::Point::new(geometry.x, geometry.y));

        let mut app = Self {
            state: AppState::Loading,
            app_update: AppUpdateState::default(),
            app_update_check: FetchState::default(),
            settings,
            paths,
            settings_saver,
            cache_saver,
            shell_writer: ShellWriter::default(),
            set_update_badge: platform::set_update_badge,
            restart_app: versi_core::auto_update::restart_app,
            http_client,
            tray_host_check: FetchState::default(),
            window: WindowState::default(),
            can_hide_window,
            window_size,
            window_position,
            window_maximized: false,
            system_theme_mode: iced::theme::Mode::None,
        };

        let init_task = app.build_init_task();
        let theme_task = platform::system_theme().map(Message::SystemThemeChanged);
        let tray_task = app.start_tray(true);
        // Minimized to the tray, if there is one: the look-up opens the window otherwise.
        let window_task = if app.settings.start_minimized && app.tray_host_check.is_loading() {
            Task::none()
        } else {
            app.open_window()
        };

        (
            app,
            Task::batch([window_task, init_task, theme_task, tray_task, cleanup_task]),
        )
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

    pub fn view(&self, _window: iced::window::Id) -> Element<'_, Message> {
        match &self.state {
            AppState::Loading => views::loading(),
            AppState::Onboarding(state) => {
                views::onboarding::view(state, self.settings.preferred_backend)
            }
            AppState::Main(state) => views::main(
                state,
                &self.app_update,
                self.restart_blocker(),
                &self.settings,
                &self.paths,
            ),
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
        let tray_active = tray::is_tray_active();
        let tick = iced::time::every(if tray_active {
            platform::TRAY_TICK
        } else {
            TICK
        })
        .map(|_| Message::Tick);

        let events = iced::event::listen_with(|event, status, id| match event {
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                shortcuts::message_for(&key, modifiers, status == iced::event::Status::Captured)
            }
            iced::Event::Window(event) => Some(Message::WindowEvent(id, event)),
            _ => None,
        });

        let tray_events = if tray_active {
            tray::subscription().map(Message::TrayEvent)
        } else {
            Subscription::none()
        };

        let is_refresh_animating =
            matches!(&self.state, AppState::Main(state) if state.refresh_spinner.is_spinning());
        let animation_tick = if is_refresh_animating {
            iced::time::every(ANIMATION_TICK).map(|_| Message::AnimationTick)
        } else {
            Subscription::none()
        };

        Subscription::batch([
            tick,
            events,
            tray_events,
            animation_tick,
            iced::system::theme_changes().map(Message::SystemThemeChanged),
        ])
    }

    /// The backend the app is working with: the active one, or else the one it would set up.
    fn backend_kind(&self) -> BackendKind {
        match &self.state {
            AppState::Main(state) => state.backend_kind,
            _ => self
                .settings
                .preferred_backend
                .unwrap_or(BackendKind::DEFAULT),
        }
    }

    fn build_init_task(&self) -> Task<Message> {
        Task::perform(init::initialize(self.backend_kind()), |result| {
            Message::Initialized(Box::new(result))
        })
    }

    /// Detect the backends again and start over with the one to use. From Main, call it only
    /// when `can_switch_backend()` holds; nothing else enforces that.
    fn reinitialize(&mut self) -> Task<Message> {
        self.state = AppState::Loading;
        self.build_init_task()
    }

    /// Brings everything derived from the installed versions and the remote data up to date:
    /// available updates, security findings, the launcher badge and the tray. Call after any
    /// of them, or the date, changes.
    fn refresh_derived(&mut self) {
        if let AppState::Main(state) = &mut self.state {
            state.updates = plan::updates(
                &state.env.installed_versions,
                &state.available_versions.latest_by_major,
            );
            state.recompute_security_findings();
            (self.set_update_badge)(!state.updates.is_empty());
        }
        self.refresh_tray();
    }
}

#[cfg(test)]
fn test_app() -> Versi {
    Versi {
        state: AppState::Main(Box::new(crate::test_fixtures::main_state())),
        app_update: AppUpdateState::default(),
        app_update_check: FetchState::default(),
        settings: AppSettings::default(),
        paths: AppPaths {
            config_dir: "/nonexistent/versi-test/config".into(),
            cache_dir: "/nonexistent/versi-test/cache".into(),
            data_dir: "/nonexistent/versi-test/data".into(),
            login_entry: "/nonexistent/versi-test/login-entry".into(),
        },
        settings_saver: BackgroundSaver::new(|_| {}),
        cache_saver: BackgroundSaver::new(|_| {}),
        shell_writer: ShellWriter::default(),
        set_update_badge: |_| {},
        restart_app: || Ok(()),
        http_client: reqwest::Client::new(),
        tray_host_check: FetchState::default(),
        window: WindowState::Open(iced::window::Id::unique()),
        can_hide_window: false,
        window_size: None,
        window_position: None,
        window_maximized: false,
        system_theme_mode: iced::theme::Mode::None,
    }
}

#[cfg(test)]
impl Versi {
    fn main_state(&self) -> &crate::state::MainState {
        match &self.state {
            AppState::Main(state) => state,
            other => panic!("expected Main state, got {other:?}"),
        }
    }

    fn main_state_mut(&mut self) -> &mut crate::state::MainState {
        match &mut self.state {
            AppState::Main(state) => state,
            other => panic!("expected Main state, got {other:?}"),
        }
    }
}

/// What `task` asks of the runtime right away. Finding out runs the task up to its first wait,
/// so never pass one that does work of its own: it would really install, or write to a file.
#[cfg(test)]
fn actions(task: Task<Message>) -> Vec<iced_runtime::Action<Message>> {
    use iced::futures::{FutureExt, StreamExt};

    let mut stream = iced_runtime::task::into_stream(task);
    std::iter::from_fn(|| stream.as_mut()?.next().now_or_never()?).collect()
}
