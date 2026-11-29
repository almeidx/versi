//! The Settings page: a label column on the left, controls on the right.

use iced::widget::{column, pick_list, row, text};
use iced::{Alignment, Element, Length};

use crate::format::format_bytes;
use crate::icon;
use crate::message::Message;
use crate::settings::{AppSettings, AppUpdateBehavior, ThemeSetting, TrayBehavior};
use crate::state::{MainState, ShellSetupStatus, ShellVerificationStatus};
use crate::theme;

use super::widgets::{self, heading, horizontal_line, muted, push};

const LABEL_WIDTH: f32 = 150.0;
const CONTROL_WIDTH: f32 = 240.0;

pub fn view<'a>(state: &'a MainState, settings: &'a AppSettings) -> Element<'a, Message> {
    widgets::page(
        "Settings",
        column![
            general(state, settings),
            horizontal_line(),
            tray(settings),
            horizontal_line(),
            shell(state, settings),
            horizontal_line(),
            advanced(state, settings),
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

    if state.detected_backends.len() > 1 {
        fields.push(field(
            "Version manager",
            dropdown(
                &state.detected_backends,
                state.backend_name,
                Message::PreferredBackendChanged,
            ),
        ));
    } else {
        fields.push(field(
            "Version manager",
            text(state.backend_name.to_string()),
        ));
    }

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
    let keeps_running = settings.tray_behavior == TrayBehavior::AlwaysRunning;
    let has_tray = settings.tray_behavior != TrayBehavior::Disabled;

    section(
        "System tray",
        vec![
            field(
                "Tray icon",
                dropdown(
                    &TrayBehavior::ALL,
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
                        settings.launch_at_login && keeps_running,
                        keeps_running.then_some(Message::LaunchAtLoginToggled),
                    ),
                    muted("Available when the tray icon keeps Versi running."),
                ]
                .spacing(4),
            ),
        ],
    )
}

fn shell<'a>(state: &'a MainState, settings: &'a AppSettings) -> Element<'a, Message> {
    let capabilities = state.backend.capabilities();
    let options = settings.shell_options_for(state.backend_name);

    let toggles = [
        (
            capabilities.supports_auto_switch,
            "Switch version automatically on cd",
            options.use_on_cd,
            Message::ShellOptionUseOnCdToggled as fn(bool) -> Message,
        ),
        (
            capabilities.supports_resolve_engines,
            "Resolve version from package.json engines",
            options.resolve_engines,
            Message::ShellOptionResolveEnginesToggled,
        ),
        (
            capabilities.supports_corepack,
            "Enable corepack",
            options.corepack_enabled,
            Message::ShellOptionCorepackEnabledToggled,
        ),
    ];
    let mut fields: Vec<Element<Message>> = toggles
        .into_iter()
        .filter(|(supported, ..)| *supported)
        .enumerate()
        .map(|(index, (_, label, checked, on_toggle))| {
            field(
                if index == 0 { "New shells" } else { "" },
                widgets::check(label, checked, Some(on_toggle)),
            )
        })
        .collect();

    let shells = &state.settings_state;
    if shells.checking_shells {
        fields.push(field("Shells", muted("Checking shell configuration…")));
    } else if shells.shell_statuses.is_empty() {
        fields.push(field("Shells", muted("No shells detected")));
    } else {
        for status in &shells.shell_statuses {
            fields.push(field(&status.shell_name, shell_status(status)));
        }
    }

    section("Shell integration", fields)
}

fn shell_status(shell: &ShellSetupStatus) -> Element<'_, Message> {
    if shell.configuring {
        return muted("Configuring…").into();
    }
    match shell.status {
        ShellVerificationStatus::Configured => row![
            icon::check(12.0).style(theme::icon_success),
            text("Configured").style(theme::success_text),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into(),
        ShellVerificationStatus::FunctionalButNotInConfig => text("Working (set up outside Versi)")
            .style(theme::success_text)
            .into(),
        ShellVerificationStatus::NoConfigFile => muted("No config file").into(),
        ShellVerificationStatus::Unsupported => {
            muted("Not available with this version manager").into()
        }
        ShellVerificationStatus::NotConfigured | ShellVerificationStatus::Error => {
            let label = if matches!(shell.status, ShellVerificationStatus::Error) {
                "Could not check"
            } else {
                "Not configured"
            };
            row![
                text(label).style(theme::warning_text),
                push("Configure", Some(Message::ConfigureShell(shell.shell_type))),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
        }
    }
}

fn advanced<'a>(state: &'a MainState, settings: &'a AppSettings) -> Element<'a, Message> {
    let log = &state.settings_state;
    let log_size = match log.log_file_size {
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
                        log.log_file_path.as_str(),
                        Message::CopyToClipboard(log.log_file_path.clone()),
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
            Self::AlwaysRunning => "Always (keep running when closed)",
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
