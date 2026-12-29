use iced::window;

mod app;
mod backend_kind;
mod cache;
mod error;
mod format;
mod fs_utils;
mod icon;
mod logging;
mod message;
mod plan;
mod saver;
mod settings;
mod shortcuts;
mod single_instance;
mod state;
mod theme;
mod tray;
mod version_query;
mod views;

#[cfg(test)]
mod test_fixtures;

fn main() -> iced::Result {
    let paths = versi_core::AppPaths::new().unwrap_or_else(|error| {
        eprintln!(
            "Error: {error}. Versi cannot determine where to store its data. Please ensure your system environment is configured correctly."
        );
        std::process::exit(1);
    });
    if let Err(error) = paths.ensure_dirs() {
        eprintln!("Error: failed to create Versi's data directories: {error}");
        std::process::exit(1);
    }

    let launch = single_instance::Launch::from_args(std::env::args_os());
    let _instance_guard =
        match single_instance::SingleInstance::acquire(&paths.instance_lock_file(), launch) {
            Ok(guard) => guard,
            Err(single_instance::AcquireError::AlreadyRunning) => return Ok(()),
            Err(error) => {
                let message = format!("failed to acquire single-instance lock: {error}");
                eprintln!("Error: {message}");
                logging::append_error(&paths.log_file(), &message);
                std::process::exit(1);
            }
        };

    let settings = settings::AppSettings::load(&paths.settings_file(), &paths.login_entry);
    logging::init_logging(&paths.log_file(), settings.debug_logging);

    log::info!("Versi {} starting", env!("CARGO_PKG_VERSION"));

    app::platform::init();

    let icon = window::icon::from_file_data(include_bytes!("../../../assets/logo.png"), None).ok();

    let (window_size, window_position) = match &settings.window_geometry {
        Some(geo) if geo.is_likely_visible() => (
            iced::Size::new(geo.width, geo.height),
            window::Position::Specific(iced::Point::new(geo.x, geo.y)),
        ),
        _ => (iced::Size::new(900.0, 620.0), window::Position::Default),
    };

    let platform_specific = app::platform::window_settings();

    iced::application(
        move || app::Versi::new(settings.clone(), paths.clone()),
        app::Versi::update,
        app::Versi::view,
    )
    .title(|state: &app::Versi| state.title())
    .subscription(|state: &app::Versi| state.subscription())
    .theme(|state: &app::Versi| state.theme())
    .settings(iced::Settings {
        default_text_size: theme::TEXT.into(),
        ..Default::default()
    })
    .window(window::Settings {
        size: window_size,
        position: window_position,
        min_size: Some(iced::Size::new(720.0, 420.0)),
        icon,
        visible: true,
        exit_on_close_request: false,
        platform_specific,
        ..Default::default()
    })
    .run()
}
