//! The window: sidebar, current page, notices and status bar, with menus and dialogs on top.

mod about;
mod dialogs;
pub mod onboarding;
mod settings;
mod shell;
pub mod versions;
mod widgets;

use iced::widget::{
    Space, button, column, container, mouse_area, progress_bar, row, stack, svg, text,
};
use iced::{Alignment, Element, Length, Theme};
use versi_backend::InstallProgress;
use versi_core::AppPaths;
use versi_core::auto_update::UpdateProgress;

use crate::format::{count, percent};
use crate::icon;
use crate::message::Message;
use crate::settings::AppSettings;
use crate::state::{
    AppUpdateState, ContextMenu, MainState, MenuTarget, Operation, Overlay, Page, RestartBlocker,
};
use crate::{plan, theme};

use widgets::{fill, horizontal_line, muted, vertical_line};

pub fn loading<'a>() -> Element<'a, Message> {
    iced::widget::center(text("Loading…").style(theme::muted)).into()
}

pub fn main<'a>(
    state: &'a MainState,
    app_update: &'a AppUpdateState,
    restart_blocker: Option<RestartBlocker>,
    settings: &'a AppSettings,
    paths: &AppPaths,
) -> Element<'a, Message> {
    let page = match state.page {
        Page::Versions => versions::view(state),
        Page::Settings => settings::view(state, settings, paths),
        Page::About => about::view(state),
    };

    let content = column![
        page,
        error_notices(state),
        horizontal_line(),
        status_bar(state)
    ];
    let window = row![
        sidebar(state, app_update, restart_blocker),
        vertical_line(),
        content
    ];

    let layers = stack![mouse_area(window).on_move(Message::CursorMoved)];
    match &state.overlay {
        Some(Overlay::Menu(menu)) => layers.push(context_menu(state, menu)),
        Some(Overlay::Dialog(modal)) => layers.push(dialogs::view(state, modal)),
        None => layers,
    }
    .into()
}

fn sidebar<'a>(
    state: &'a MainState,
    app_update: &'a AppUpdateState,
    restart_blocker: Option<RestartBlocker>,
) -> Element<'a, Message> {
    let mut sidebar = column![
        nav_item(icon::layers(15.0), "Versions", Page::Versions, state.page),
        nav_item(icon::settings(15.0), "Settings", Page::Settings, state.page),
        nav_item(icon::info(15.0), "About", Page::About, state.page),
        Space::new().height(Length::Fill),
    ]
    .spacing(2)
    .padding(8);

    let engine = match &state.backend_version {
        Some(version) => format!("{} {version}", state.backend_kind),
        None => state.backend_kind.to_string(),
    };
    let default = state
        .env
        .default_version
        .map_or_else(|| "none".to_string(), |version| version.to_string());
    let mut facts = column![fact("Default", default), fact("Engine", engine)]
        .spacing(8)
        .padding([4, 8]);

    if let Some(update) = &state.backend_update {
        facts = facts.push(widgets::link(
            format!("{} {} available", state.backend_kind, update.latest_version),
            Message::OpenBackendUpdate,
        ));
    }
    facts = facts.extend(app_update_notice(app_update, restart_blocker));

    sidebar = sidebar.push(facts);

    container(sidebar)
        .width(theme::SIDEBAR_WIDTH)
        .height(Length::Fill)
        .style(theme::chrome)
        .into()
}

fn nav_item<'a>(
    icon: svg::Svg<'a, Theme>,
    label: &'a str,
    page: Page,
    current: Page,
) -> Element<'a, Message> {
    button(
        row![icon, text(label)]
            .spacing(8)
            .align_y(Alignment::Center),
    )
    .on_press(Message::Navigate(page))
    .padding([6, 8])
    .width(Length::Fill)
    .style(theme::selectable(page == current))
    .into()
}

fn fact(label: &str, value: String) -> Element<'_, Message> {
    column![
        text(label).size(theme::TEXT_TINY).style(theme::muted),
        text(value).size(theme::TEXT_SMALL),
    ]
    .spacing(1)
    .into()
}

fn app_update_notice(
    app_update: &AppUpdateState,
    restart_blocker: Option<RestartBlocker>,
) -> Option<Element<'_, Message>> {
    let notice = match app_update {
        AppUpdateState::NoUpdate => return None,
        AppUpdateState::Available(update) => {
            let version = &update.latest_version;
            let (notice, links) = if update.download.is_some() {
                (
                    format!("Versi {version} is available"),
                    row![
                        widgets::link("Update", Message::StartAppUpdate),
                        widgets::link("Release notes", Message::OpenAppUpdate),
                    ],
                )
            } else if versi_core::UPDATES_THROUGH_PACKAGE_MANAGER {
                (
                    format!("Versi {version} is available from your package manager"),
                    row![widgets::link("Release notes", Message::OpenAppUpdate)],
                )
            } else {
                (
                    format!("Versi {version} is available"),
                    row![widgets::link("Download", Message::OpenAppUpdate)],
                )
            };
            column![muted(notice), links.spacing(10)].spacing(2).into()
        }
        AppUpdateState::InProgress { update, progress } => {
            let version = &update.latest_version;
            muted(match progress {
                UpdateProgress::Downloading { downloaded, total } => format!(
                    "Downloading Versi {version}… {}%",
                    percent(*downloaded, *total)
                ),
                UpdateProgress::Extracting | UpdateProgress::Applying => {
                    format!("Installing Versi {version}…")
                }
            })
            .into()
        }
        AppUpdateState::ReadyToRestart(update) => column![
            muted(format!("Versi {} is ready", update.latest_version)),
            widgets::link("Restart to update", Message::RestartApp),
        ]
        .spacing(2)
        .into(),
        // The reason comes last: it takes the place of "Restart to update", so the second click
        // of a double click does not land on the link that calls the restart off.
        AppUpdateState::RestartWhenIdle(update) => column![
            muted(format!("Will restart into Versi {}", update.latest_version)),
            widgets::link("Cancel restart", Message::CancelRestart),
        ]
        .extend(restart_blocker.map(|blocker| muted(restart_blocker_text(blocker)).into()))
        .spacing(2)
        .into(),
        AppUpdateState::Restarting(update) => {
            muted(format!("Restarting into Versi {}…", update.latest_version)).into()
        }
        AppUpdateState::Failed { error, .. } => column![
            text(format!("Update failed: {error}"))
                .size(theme::TEXT_SMALL)
                .style(theme::danger_text),
            row![
                widgets::link("Retry", Message::StartAppUpdate),
                widgets::link("Download", Message::OpenAppUpdate),
            ]
            .spacing(10),
        ]
        .spacing(2)
        .into(),
    };
    Some(notice)
}

fn restart_blocker_text(blocker: RestartBlocker) -> String {
    match blocker {
        RestartBlocker::Setup => "Waiting for setup".to_string(),
        RestartBlocker::Operations(running) => {
            format!("Waiting for {}", count(running, "operation", "operations"))
        }
        RestartBlocker::ShellWrites => "Waiting for shell setup".to_string(),
        RestartBlocker::Dialog => "Dismissing the dialog cancels the restart".to_string(),
        RestartBlocker::FailureReport => "Waiting for the error to close".to_string(),
    }
}

/// Failed operations, newest last; each stays until dismissed or expired.
fn error_notices(state: &MainState) -> Element<'_, Message> {
    column(state.notices.iter().map(|notice| {
        container(
            row![
                text(&notice.message)
                    .size(theme::TEXT_SMALL)
                    .width(Length::Fill),
                button(icon::close(12.0))
                    .on_press(Message::DismissNotice(notice.id))
                    .padding(4)
                    .style(theme::flat_button),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([4, 12])
        .width(Length::Fill)
        .style(theme::notice_danger)
        .into()
    }))
    .into()
}

fn status_bar(state: &MainState) -> Element<'_, Message> {
    let summary = format!(
        "{} installed",
        count(state.env.installed_versions.len(), "version", "versions")
    );

    let mut bar = row![muted(summary)].spacing(12).align_y(Alignment::Center);

    let vulnerable = state
        .security_findings
        .values()
        .filter(|finding| !finding.advisory_ids.is_empty())
        .count();
    if vulnerable > 0 {
        bar = bar.push(
            row![
                icon::warning(12.0),
                text(format!("{vulnerable} with known vulnerabilities"))
                    .size(theme::TEXT_SMALL)
                    .style(theme::warning_text),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
    }

    bar = bar.push(fill());
    bar = activity(state, bar);

    container(bar)
        .padding([0, 12])
        .height(28)
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .style(theme::chrome)
        .into()
}

fn activity<'a>(
    state: &'a MainState,
    mut bar: iced::widget::Row<'a, Message>,
) -> iced::widget::Row<'a, Message> {
    let queue = &state.operation_queue;
    let current = queue
        .running()
        .next()
        .map(|operation| operation_text(operation, queue.install_progress(operation.version())));

    if let Some(batch) = queue.batch() {
        bar = bar.push(muted(format!(
            "{} — {} of {}",
            batch.label,
            batch.done + 1,
            batch.total
        )));
        #[allow(clippy::cast_precision_loss)]
        let fraction = batch.done as f32 / batch.total as f32;
        bar = bar.push(
            progress_bar(0.0..=1.0, fraction)
                .length(120)
                .girth(4)
                .style(theme::progress),
        );
        bar = bar.push(
            button(text("Cancel").size(theme::TEXT_TINY))
                .on_press(Message::CancelBatch)
                .padding([2, 8])
                .style(theme::push),
        );
    } else if let Some(current) = current {
        bar = bar.push(muted(current));
        let waiting = queue.len() - 1;
        if waiting > 0 {
            bar = bar.push(muted(format!("+{waiting} more")));
        }
    } else if state.env.load.is_loading() {
        bar = bar.push(muted("Refreshing…"));
    }
    bar
}

fn operation_text(operation: Operation, progress: Option<&InstallProgress>) -> String {
    match operation {
        Operation::Install { version } => {
            let progress = install_progress_text(progress);
            format!("Installing {version} — {progress}")
        }
        Operation::Uninstall { version } => format!("Uninstalling {version}…"),
        Operation::SetDefault { version } => format!("Setting {version} as default…"),
    }
}

/// "48%", or the phase the install is in.
pub(super) fn install_progress_text(progress: Option<&InstallProgress>) -> String {
    match progress {
        Some(InstallProgress::Downloading {
            downloaded_bytes,
            total_bytes,
        }) => format!("{}%", percent(*downloaded_bytes, *total_bytes)),
        Some(InstallProgress::Extracting) => "extracting…".to_string(),
        Some(InstallProgress::Configuring) => "configuring…".to_string(),
        None => "starting…".to_string(),
    }
}

/// The context menu at the cursor, pulled back inside the window when it would overflow.
fn context_menu<'a>(state: &'a MainState, menu: &'a ContextMenu) -> Element<'a, Message> {
    const ITEM_HEIGHT: f32 = 30.0;

    let dismiss = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
        .on_press(Message::CloseContextMenu)
        .on_right_press(Message::CloseContextMenu);

    let placed = iced::widget::responsive(move |window| {
        let items = menu_items(state, menu.target);
        #[allow(clippy::cast_precision_loss)]
        let height = items.len() as f32 * ITEM_HEIGHT;
        let x = menu
            .position
            .x
            .min(window.width - theme::MENU_WIDTH - 4.0)
            .max(0.0);
        let y = menu.position.y.min(window.height - height - 4.0).max(0.0);

        let menu_box = container(column(items))
            .padding(4)
            .width(theme::MENU_WIDTH)
            .style(theme::popup);
        column![
            Space::new().height(y),
            row![Space::new().width(x), menu_box],
        ]
        .into()
    });

    stack![dismiss, placed].into()
}

fn menu_items<'a>(state: &MainState, target: MenuTarget) -> Vec<Element<'a, Message>> {
    let item = |label: String, message: Message| -> Element<'a, Message> {
        button(text(label))
            .on_press(message)
            .padding([5, 10])
            .width(Length::Fill)
            .style(theme::menu_item)
            .into()
    };
    let danger_item = |label: String, message: Message| -> Element<'a, Message> {
        button(text(label))
            .on_press(message)
            .padding([5, 10])
            .width(Length::Fill)
            .style(theme::menu_item_danger)
            .into()
    };
    let separator =
        || -> Element<'a, Message> { container(horizontal_line()).padding([3, 0]).into() };

    let mut items: Vec<Element<Message>> = Vec::new();
    match target {
        MenuTarget::Version(version) => {
            if state.env.installed_set.contains(&version) {
                if state.env.default_version != Some(version) {
                    items.push(item("Set as Default".into(), Message::SetDefault(version)));
                }
                items.push(danger_item(
                    "Uninstall".into(),
                    Message::RequestUninstall(version),
                ));
            } else {
                items.push(item("Install".into(), Message::StartInstall(version)));
            }
            items.push(separator());
            items.push(item("Details…".into(), Message::ShowVersionDetail(version)));
            items.push(item(
                "Copy Version Number".into(),
                Message::CopyToClipboard(version.to_string()),
            ));
            items.push(item(
                "Open Changelog".into(),
                Message::OpenChangelog(version),
            ));
        }
        MenuTarget::Major(major) => {
            if let Some(update) = state.update_for(major) {
                items.push(item(
                    format!("Update to {}", update.to),
                    Message::UpdateMajor(major),
                ));
                items.push(separator());
            }
            if !plan::older_in_major(&state.env.installed_versions, major).is_empty() {
                items.push(danger_item(
                    "Remove Older Versions…".into(),
                    Message::RequestRemoveOlder(major),
                ));
            }
            items.push(danger_item(
                format!("Remove All Node {major} Versions…"),
                Message::RequestRemoveMajor(major),
            ));
        }
    }

    items
}
