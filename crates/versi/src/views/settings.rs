//! The Settings page: a label column on the left, controls on the right.

use iced::widget::{column, pick_list, row, text};
use iced::{Alignment, Element, Length};
use versi_core::AppPaths;

use crate::format::format_bytes;
use crate::message::Message;
use crate::settings::{AppSettings, AppUpdateBehavior, ThemeSetting, TrayBehavior};
use crate::state::MainState;
use crate::theme;

use super::widgets::{self, heading, horizontal_line, muted, push};

const LABEL_WIDTH: f32 = 150.0;
const CONTROL_WIDTH: f32 = 240.0;

pub fn view<'a>(
    state: &'a MainState,
    settings: &'a AppSettings,
    paths: &AppPaths,
) -> Element<'a, Message> {
    widgets::page(
        "Settings",
        column![
            general(state, settings),
            horizontal_line(),
            tray(settings),
            horizontal_line(),
            shell(state, settings),
            horizontal_line(),
            advanced(state, settings, paths),
        ]
        .spacing(16)
        .max_width(640),
    )
}

/// One form line: label on the left, control and optional hint on the right.
fn field<'a>(label: &'a str, control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    row![
        text(label).width(LABEL_WIDTH).style(theme::muted),
        control.into(),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

fn section<'a>(title: &'a str, fields: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    column![heading(title), column(fields).spacing(10)]
        .spacing(10)
        .into()
}

fn dropdown<'a, T>(
    options: &'a [T],
    selected: T,
    on_select: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message>
where
    T: ToString + PartialEq + Clone + 'a,
{
    pick_list(options, Some(selected), on_select)
        .text_size(theme::TEXT)
        .padding([4, 8])
        .width(CONTROL_WIDTH)
        .style(theme::dropdown)
        .menu_style(theme::dropdown_menu)
        .into()
}

fn general<'a>(state: &'a MainState, settings: &'a AppSettings) -> Element<'a, Message> {
    let mut fields = vec![field(
        "Appearance",
        dropdown(&ThemeSetting::ALL, settings.theme, Message::ThemeChanged),
    )];

    let backend = text(state.backend_kind.to_string());
    let backend: Element<Message> = if state.detected_backends.len() <= 1 {
        backend.into()
    } else if state.can_switch_backend() {
        dropdown(
            &state.detected_backends,
            state.backend_kind,
            Message::PreferredBackendChanged,
        )
    } else {
        column![
            backend,
            muted("Can be changed once every queued or running operation has finished."),
        ]
        .spacing(4)
        .into()
    };
    fields.push(field("Version manager", backend));

    fields.push(field(
        "App updates",
        dropdown(
            &AppUpdateBehavior::ALL,
            settings.app_update_behavior,
            Message::AppUpdateBehaviorChanged,
        ),
    ));

    section("General", fields)
}

fn tray(settings: &AppSettings) -> Element<'_, Message> {
    let keeps_running = matches!(settings.tray_behavior, TrayBehavior::AlwaysRunning { .. });
    let has_tray = settings.tray_behavior != TrayBehavior::Disabled;

    section(
        "System tray",
        vec![
            field(
                "Tray icon",
                dropdown(
                    settings.tray_behavior.choices(),
                    settings.tray_behavior,
                    Message::TrayBehaviorChanged,
                ),
            ),
            field(
                "",
                widgets::check(
                    "Start minimized to tray",
                    settings.start_minimized,
                    has_tray.then_some(Message::StartMinimizedToggled),
                ),
            ),
            field(
                "",
                column![
                    widgets::check(
                        "Launch at login",
                        settings.tray_behavior.launches_at_login(),
                        keeps_running.then_some(|launch_at_login| {
                            Message::TrayBehaviorChanged(TrayBehavior::AlwaysRunning {
                                launch_at_login,
                            })
                        }),
                    ),
                    muted(
                        "Available when the tray icon keeps Versi running. Otherwise your \
                         system's autostart settings decide.",
                    ),
                ]
                .spacing(4),
            ),
        ],
    )
}

fn shell<'a>(state: &'a MainState, settings: &'a AppSettings) -> Element<'a, Message> {
    let mut fields: Vec<Element<Message>> = state
        .backend
        .shell_flags()
        .iter()
        .enumerate()
        .map(|(index, flag)| {
            let key = flag.key;
            field(
                if index == 0 { "New shells" } else { "" },
                widgets::check(
                    flag.label,
                    settings.shell_flag(state.backend_kind, flag),
                    Some(move |enabled| Message::ShellFlagToggled(key, enabled)),
                ),
            )
        })
        .collect();

    let shells = &state.shells;
    if shells.is_checking() {
        fields.push(field("Shells", muted("Checking shell configuration…")));
    } else if shells.shells().is_empty() {
        fields.push(field("Shells", muted("No shells detected")));
    } else {
        for shell in shells.shells() {
            fields.push(field(shell.shell_type.name(), super::shell::status(shell)));
        }
    }

    section("Shell integration", fields)
}

fn advanced<'a>(
    state: &'a MainState,
    settings: &'a AppSettings,
    paths: &AppPaths,
) -> Element<'a, Message> {
    let log_file_path = paths.log_file().to_string_lossy().into_owned();
    let log_size = match state.log_file_size {
        Some(0) => "empty".to_string(),
        Some(size) => format_bytes(size),
        None => "not created yet".to_string(),
    };

    section(
        "Advanced",
        vec![
            field(
                "Logging",
                widgets::check(
                    "Write debug log",
                    settings.debug_logging,
                    Some(Message::DebugLoggingToggled),
                ),
            ),
            field(
                "Log file",
                column![
                    row![
                        push("Show in Folder", Some(Message::RevealLogFile)),
                        push("Clear", Some(Message::ClearLogFile)),
                        muted(log_size),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    widgets::link(
                        log_file_path.clone(),
                        Message::CopyToClipboard(log_file_path),
                    ),
                ]
                .spacing(4)
                .width(Length::Fill),
            ),
            field(
                "Settings file",
                push("Show in Folder", Some(Message::RevealSettingsFile)),
            ),
        ],
    )
}

impl std::fmt::Display for ThemeSetting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::System => "Follow system",
            Self::Light => "Light",
            Self::Dark => "Dark",
        })
    }
}

impl std::fmt::Display for TrayBehavior {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::WhenWindowOpen => "While the window is open",
            Self::AlwaysRunning { .. } => "Always (keep running when closed)",
            Self::Disabled => "Never",
        })
    }
}

impl std::fmt::Display for AppUpdateBehavior {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::DoNotCheck => "Never check",
            Self::CheckPeriodically => "Notify me",
            Self::AutomaticallyUpdate => "Install automatically",
        })
    }
}
