//! The Versions page: toolbar with search and quick actions over a table of release lines.

use iced::widget::{
    Space, button, column, container, mouse_area, row, scrollable, text, text_input,
};
use iced::{Alignment, Element, Length};
use versi_backend::{InstalledVersion, NodeVersion, RemoteVersion};

use crate::format::count;
use crate::icon;
use crate::message::Message;
use crate::state::{MainState, MenuTarget, NetworkStatus, Operation, RemoteKind};
use crate::{plan, theme};

use super::widgets::{self, SEMIBOLD, fill, horizontal_line, muted, push};

pub const SEARCH_INPUT_ID: &str = "search-input";
pub const LIST_ID: &str = "version-list";

const COL_VERSION: f32 = 170.0;
const COL_DATE: f32 = 90.0;
const COL_ACTIONS: f32 = 190.0;
const ROW_HEIGHT: f32 = 32.0;
const INDENT: f32 = 22.0;

pub fn view(state: &MainState) -> Element<'_, Message> {
    let mut page = column![toolbar(state), horizontal_line()];

    if let Some(notice) = data_notice(state) {
        page = page.push(notice).push(horizontal_line());
    }

    let body: Element<Message> = if state.is_searching() {
        search_results(state)
    } else {
        release_lines(state)
    };

    page.push(table_header())
        .push(horizontal_line())
        .push(body)
        .height(Length::Fill)
        .into()
}

fn toolbar(state: &MainState) -> Element<'_, Message> {
    let idle = state.operation_queue.batch().is_none();

    let updates = state.updates.len();
    let update_label = if updates > 0 {
        format!("Update All ({updates})")
    } else {
        "Update All".to_string()
    };
    let removable = state.cleanup(true, true).len();

    let search = text_input(
        "Search versions: 22, lts, jod, latest…",
        &state.search_query,
    )
    .id(SEARCH_INPUT_ID)
    .on_input(Message::SearchChanged)
    .padding([5, 8])
    .width(Length::Fill)
    .style(theme::input);

    let refresh = icon::refresh(15.0).rotation(state.refresh_spinner.angle());

    let mut bar = row![container(search).width(300)]
        .spacing(8)
        .align_y(Alignment::Center);

    if state.is_searching() {
        bar = bar
            .push(widgets::check(
                "LTS only",
                state.lts_only,
                Some(Message::LtsOnlyToggled),
            ))
            .push(widgets::check(
                "Hide installed",
                state.hide_installed,
                Some(Message::HideInstalledToggled),
            ));
    }

    bar = bar
        .push(fill())
        .push(widgets::tip(
            push(
                update_label,
                (idle && updates > 0).then_some(Message::OpenUpdateAll),
            ),
            "Install the newest release of every installed major",
        ))
        .push(widgets::tip(
            push(
                "Clean Up…",
                (idle && removable > 0).then_some(Message::OpenCleanUp),
            ),
            "Remove older and end-of-life versions",
        ))
        .push(widgets::tip(
            button(refresh)
                .on_press(Message::RefreshEnvironment)
                .padding(6)
                .style(theme::flat_button),
            "Refresh",
        ));

    container(bar).padding([8, 12]).width(Length::Fill).into()
}

/// One strip for everything that went wrong loading remote data.
fn data_notice(state: &MainState) -> Option<Element<'_, Message>> {
    let remote = &state.available_versions;
    let failed = |kind| remote.fetch(kind).error().is_some();
    let message = match remote.network_status() {
        NetworkStatus::Offline => "Could not load the list of Node.js releases.".to_string(),
        NetworkStatus::Stale => {
            "Could not refresh the list of Node.js releases; showing saved data.".to_string()
        }
        NetworkStatus::Fetching | NetworkStatus::Online => {
            if remote.schedule.is_none() && failed(RemoteKind::Schedule) {
                "Release schedule unavailable; end-of-life status may be missing.".to_string()
            } else if remote.security_advisories.is_none() && failed(RemoteKind::Advisories) {
                "Security advisories unavailable; vulnerability warnings may be missing."
                    .to_string()
            } else if remote.metadata.is_none() && failed(RemoteKind::Metadata) {
                "Release details unavailable; dates may be missing.".to_string()
            } else {
                return None;
            }
        }
    };

    Some(
        container(
            row![
                icon::warning(13.0),
                text(message).size(theme::TEXT_SMALL).width(Length::Fill),
                widgets::link("Retry", Message::RetryRemoteData),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([6, 12])
        .width(Length::Fill)
        .style(theme::notice_warning)
        .into(),
    )
}

/// The four columns every table row shares. A row without a date gives that room to its
/// actions.
fn cells<'a>(
    version: impl Into<Element<'a, Message>>,
    status: impl Into<Element<'a, Message>>,
    date: Option<Element<'a, Message>>,
    actions: impl Into<Element<'a, Message>>,
) -> iced::widget::Row<'a, Message> {
    const SPACING: f32 = 12.0;

    let mut cells = row![
        container(version).width(COL_VERSION),
        container(status).width(Length::Fill).clip(true),
    ];
    let mut actions_width = COL_ACTIONS;
    match date {
        Some(date) => cells = cells.push(container(date).width(COL_DATE)),
        None => actions_width += COL_DATE + SPACING,
    }
    cells
        .push(
            container(actions)
                .width(actions_width)
                .align_x(Alignment::End),
        )
        .spacing(SPACING)
        .padding([0, 12])
        .height(ROW_HEIGHT)
        .align_y(Alignment::Center)
}

fn table_header<'a>() -> Element<'a, Message> {
    let title = |label: &'a str| text(label).size(theme::TEXT_TINY).style(theme::muted);
    container(
        cells(
            title("Version"),
            title("Status"),
            Some(title("Released").into()),
            Space::new(),
        )
        .height(24),
    )
    .style(theme::chrome)
    .into()
}

fn section(label: &str) -> Element<'_, Message> {
    container(
        text(label)
            .size(theme::TEXT_TINY)
            .font(SEMIBOLD)
            .style(theme::muted),
    )
    .padding(iced::Padding::from([4, 12]).top(10))
    .into()
}

fn scroll(rows: iced::widget::Column<'_, Message>) -> Element<'_, Message> {
    scrollable(
        rows.width(Length::Fill)
            .padding(iced::Padding::ZERO.bottom(12)),
    )
    .id(LIST_ID)
    .on_scroll(|viewport| Message::ListScrolled(viewport.absolute_offset()))
    .style(theme::scroll)
    .height(Length::Fill)
    .into()
}

fn release_lines(state: &MainState) -> Element<'_, Message> {
    let env = &state.env;
    let remote = &state.available_versions;

    if env.load.is_loading() && env.installed_versions.is_empty() {
        return iced::widget::center(muted("Loading installed versions…")).into();
    }
    if let Some(error) = env.load.error() {
        return iced::widget::center(
            column![
                text("Could not load installed versions"),
                muted(error.to_string()),
                push("Retry", Some(Message::RefreshEnvironment)),
            ]
            .spacing(8)
            .align_x(Alignment::Center),
        )
        .padding(24)
        .into();
    }

    let mut rows = column![section("INSTALLED")];
    if env.installed_versions.is_empty() {
        rows = rows.push(
            container(muted(
                "Nothing installed yet. Install a release line below, or search for a specific version.",
            ))
            .padding([6, 12]),
        );
    }
    for group in env.groups() {
        rows = rows.push(group_row(state, group));
        if env.is_expanded(group[0].version.major) {
            for version in group {
                rows = rows.push(installed_row(state, version));
            }
        }
    }
    if state.backend.single_version() && !env.installed_versions.is_empty() {
        rows = rows.push(
            container(muted(format!(
                "{} keeps a single global Node.js version. Installing another one replaces it.",
                state.backend_kind
            )))
            .padding([6, 12]),
        );
    }

    let installable = plan::installable_lines(
        &env.installed_versions,
        &remote.latest_by_major,
        remote.schedule.as_ref(),
        state.today,
    );
    if !installable.is_empty() {
        rows = rows.push(section("AVAILABLE"));
        for latest in installable {
            rows = rows.push(installable_row(state, latest));
        }
    }

    scroll(rows)
}

/// "LTS · Jod", "Current", "End-of-life", …
fn line_status<'a>(state: &MainState, major: u32) -> Element<'a, Message> {
    let schedule = state.available_versions.schedule.as_ref();
    let phase = plan::phase(schedule, major, state.today);
    let codename = schedule
        .and_then(|schedule| schedule.versions.get(&major))
        .and_then(|line| line.codename.as_deref())
        // The schedule has an empty codename for a line that is not named yet.
        .filter(|codename| !codename.is_empty());
    let label = match (phase, codename) {
        (Some(phase @ (plan::Phase::Lts | plan::Phase::Maintenance)), Some(codename)) => {
            format!("{} · {codename}", phase.label())
        }
        (Some(phase), _) => phase.label().to_string(),
        (None, _) => String::new(),
    };
    let label = text(label).size(theme::TEXT_SMALL);
    if phase == Some(plan::Phase::EndOfLife) {
        label.style(theme::warning_text).into()
    } else {
        label.style(theme::muted).into()
    }
}

/// The row for the installed versions of one major.
fn group_row<'a>(state: &'a MainState, versions: &'a [InstalledVersion]) -> Element<'a, Message> {
    let major = versions[0].version.major;
    let is_expanded = state.env.is_expanded(major);
    let chevron = if is_expanded {
        icon::chevron_down(12.0)
    } else {
        icon::chevron_right(12.0)
    };
    let mut status = row![line_status(state, major)]
        .spacing(10)
        .align_y(Alignment::Center);
    if !is_expanded {
        status = status.push(muted(count(versions.len(), "version", "versions")));
        if versions.iter().any(|version| version.is_default) {
            status = status.push(default_marker());
        }
    }

    let mut actions = row![].spacing(6).align_y(Alignment::Center);
    if let Some(update) = state.update_for(major) {
        actions = actions.push(install_action(
            state,
            update.to,
            format!("Update to {}", update.to),
            Message::UpdateMajor(major),
        ));
    }
    actions = actions.push(
        button(icon::more(14.0))
            .on_press(Message::ShowContextMenu(MenuTarget::Major(major)))
            .padding(5)
            .style(theme::flat_button),
    );

    let line = cells(
        row![chevron, text(format!("Node {major}")).font(SEMIBOLD)]
            .spacing(6)
            .align_y(Alignment::Center),
        status,
        None,
        actions,
    );

    mouse_area(
        button(line)
            .on_press(Message::VersionGroupToggled { major })
            .padding(0)
            .style(theme::flat_button),
    )
    .on_right_press(Message::ShowContextMenu(MenuTarget::Major(major)))
    .into()
}

fn default_marker<'a>() -> Element<'a, Message> {
    row![
        icon::check(12.0).style(theme::icon_accent),
        text("Default")
            .size(theme::TEXT_SMALL)
            .style(theme::accent_text),
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .into()
}

fn release_date(state: &MainState, version: NodeVersion) -> Element<'_, Message> {
    let date = state
        .available_versions
        .meta(version)
        .map_or("", |meta| meta.date.as_str());
    muted(date).into()
}

/// A selectable row for one concrete version, with its context menu.
fn version_row<'a>(
    state: &MainState,
    version: NodeVersion,
    line: iced::widget::Row<'a, Message>,
) -> Element<'a, Message> {
    mouse_area(
        button(line)
            .on_press(Message::SelectVersion(version))
            .padding(0)
            .style(theme::selectable(state.selection.is_on(version))),
    )
    .on_right_press(Message::ShowContextMenu(MenuTarget::Version(version)))
    .into()
}

fn installed_row<'a>(
    state: &'a MainState,
    installed: &'a InstalledVersion,
) -> Element<'a, Message> {
    let version = installed.version;
    let is_default = state.env.default_version == Some(version);

    let mut status = row![].spacing(10).align_y(Alignment::Center);
    if is_default {
        status = status.push(default_marker());
    }
    let advisories = state
        .security_findings
        .get(&version)
        .map_or(0, |finding| finding.advisory_ids.len());
    if advisories > 0 {
        status = status.push(
            row![
                icon::warning(12.0),
                muted(count(
                    advisories,
                    "known vulnerability",
                    "known vulnerabilities"
                )),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
    }

    let actions: Element<Message> = if let Some(status) = operation_status(state, version) {
        muted(status).into()
    } else {
        let mut buttons = row![].spacing(6);
        if !is_default {
            buttons = buttons.push(push("Set Default", Some(Message::SetDefault(version))));
        }
        buttons
            .push(push("Uninstall", Some(Message::RequestUninstall(version))))
            .into()
    };

    version_row(
        state,
        version,
        cells(
            row![Space::new().width(INDENT), text(version.to_string())],
            status,
            Some(release_date(state, version)),
            actions,
        ),
    )
}

/// What is being done to `version`, while it has an operation running or queued.
fn operation_status(state: &MainState, version: NodeVersion) -> Option<String> {
    let queue = &state.operation_queue;
    match queue.active_operation_for(version) {
        Some(Operation::Install { .. }) => Some(format!(
            "Installing — {}",
            super::install_progress_text(queue.install_progress(version))
        )),
        Some(Operation::Uninstall { .. }) => Some("Uninstalling…".to_string()),
        Some(Operation::SetDefault { .. }) => Some("Setting default…".to_string()),
        None => queue
            .has_pending_for_version(version)
            .then(|| "Queued".to_string()),
    }
}

/// An install button, or the progress of the install it started.
fn install_action<'a>(
    state: &MainState,
    version: NodeVersion,
    label: String,
    message: Message,
) -> Element<'a, Message> {
    match operation_status(state, version) {
        Some(status) => muted(status).into(),
        None => push(label, Some(message)).into(),
    }
}

fn installable_row(state: &MainState, latest: NodeVersion) -> Element<'_, Message> {
    mouse_area(cells(
        text(format!("Node {}", latest.major)).font(SEMIBOLD),
        line_status(state, latest.major),
        Some(release_date(state, latest)),
        install_action(
            state,
            latest,
            format!("Install {latest}"),
            Message::StartInstall(latest),
        ),
    ))
    .on_right_press(Message::ShowContextMenu(MenuTarget::Version(latest)))
    .into()
}

fn search_results(state: &MainState) -> Element<'_, Message> {
    let remote = &state.available_versions;
    let results = state.search_results();

    if results.is_empty() {
        let message = if remote.versions.is_empty() {
            "The list of Node.js releases is not loaded yet."
        } else {
            "No versions match your search."
        };
        return iced::widget::center(muted(message)).into();
    }

    scroll(column(
        results
            .into_iter()
            .map(|version| search_row(state, version)),
    ))
}

fn search_row<'a>(state: &'a MainState, remote: &'a RemoteVersion) -> Element<'a, Message> {
    let version = remote.version;
    let is_security_release = state
        .available_versions
        .meta(version)
        .is_some_and(|meta| meta.security);

    let mut status = row![line_status(state, version.major)]
        .spacing(10)
        .align_y(Alignment::Center);
    if is_security_release {
        status = status.push(muted("Security release"));
    }
    if state.env.default_version == Some(version) {
        status = status.push(default_marker());
    }

    let actions: Element<Message> = if state.env.installed_set.contains(&version) {
        row![
            icon::check(12.0).style(theme::icon_success),
            text("Installed")
                .size(theme::TEXT_SMALL)
                .style(theme::success_text),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .into()
    } else {
        install_action(
            state,
            version,
            "Install".to_string(),
            Message::StartInstall(version),
        )
    };

    version_row(
        state,
        version,
        cells(
            text(version.to_string()),
            status,
            Some(release_date(state, version)),
            actions,
        ),
    )
}
