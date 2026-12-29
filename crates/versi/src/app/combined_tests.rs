//! Rules that only show when several state machines meet: the operation queue, the shell writer,
//! the tray, the window, a restart into an update, overlays, reloads, onboarding and backend
//! switches.

use std::cell::Cell;
use std::time::Duration;

use iced_runtime::Action;
use tempfile::tempdir;
use versi_backend::{DetectedBackend, NodeVersion, ShellType};
use versi_core::AppUpdate;
use versi_shell::VerificationResult;

use super::{Versi, actions, test_app};
use crate::backend_kind::BackendKind;
use crate::error::AppError;
use crate::message::{InitResult, Message};
use crate::settings::TrayBehavior;
use crate::state::{
    AppState, AppUpdateState, BackendInstall, MenuTarget, OnboardingStep, Operation, RemoteData,
};
use crate::test_fixtures::{installed, main_state_for, remote};
use crate::tray::{self, TestIcon, TrayMessage};

const BACKENDS: [BackendKind; 3] = [BackendKind::Fnm, BackendKind::Nvm, BackendKind::Pnpm];

fn version(text: &str) -> NodeVersion {
    text.parse().expect("test version should parse")
}

fn failure() -> AppError {
    AppError::operation_failed("Test", "boom".to_string())
}

fn initialized(kind: BackendKind) -> Message {
    Message::Initialized(Box::new(InitResult {
        backend: Some((
            kind,
            DetectedBackend {
                version: None,
                manager: kind.provider().default_manager(),
            },
        )),
        detected_backends: BACKENDS.to_vec(),
    }))
}

/// An app on `kind`, with every backend detected and an update from v22.3.0 to v22.8.0.
fn app_on(kind: BackendKind) -> Versi {
    let mut app = test_app();
    *app.main_state_mut() = main_state_for(kind);
    let state = app.main_state_mut();
    state.detected_backends = BACKENDS.to_vec();
    state.env.update_versions(vec![
        installed("v22.3.0", true),
        installed("v22.1.0", false),
        installed("v20.0.0", false),
    ]);
    state
        .available_versions
        .store(RemoteData::Versions(vec![remote("v22.8.0", None)]));
    app.refresh_derived();
    app
}

fn finish(app: &mut Versi, operation: Operation, result: Result<(), AppError>) {
    let _ = app.update(Message::OperationComplete { operation, result });
}

fn running(app: &Versi) -> Vec<Operation> {
    app.main_state().operation_queue.running().collect()
}

fn update_all(app: &mut Versi) {
    let _ = app.update(Message::OpenUpdateAll);
    let _ = app.update(Message::UpdateAllRemoveOldToggled(true));
    let _ = app.update(Message::ConfirmUpdateAll);
}

/// Whether choosing nvm starts the app over.
fn switches(app: &mut Versi) -> bool {
    let _ = app.update(Message::PreferredBackendChanged(BackendKind::Nvm));
    matches!(app.state, AppState::Loading)
}

#[test]
fn a_cancelled_or_failed_batch_blocks_a_switch_until_its_last_running_step_ends() {
    for fail in [false, true] {
        let mut app = app_on(BackendKind::Fnm);
        let user_step = Operation::Install {
            version: version("v18.0.0"),
        };
        let batch_step = Operation::Install {
            version: version("v22.8.0"),
        };
        update_all(&mut app);
        let _ = app.update(Message::StartInstall(user_step.version()));
        assert_eq!(running(&app), [batch_step]);

        if !fail {
            let _ = app.update(Message::CancelBatch);
        }
        assert!(!switches(&mut app));
        finish(
            &mut app,
            batch_step,
            if fail { Err(failure()) } else { Ok(()) },
        );
        assert_eq!(running(&app), [user_step]);
        assert!(!switches(&mut app));

        finish(&mut app, user_step, Ok(()));
        assert!(switches(&mut app));
    }
}

thread_local! {
    static LAUNCHES: Cell<u32> = const { Cell::new(0) };
}

/// An app that was asked to restart while it installs v24.0.0, and counts its `LAUNCHES`.
fn app_waiting_to_restart(can_hide_window: bool) -> Versi {
    let mut app = app_on(BackendKind::Fnm);
    app.can_hide_window = can_hide_window;
    app.app_update = AppUpdateState::ReadyToRestart(AppUpdate {
        latest_version: "9.9.9".to_string(),
        release_url: "https://example.com/release".to_string(),
        download: None,
    });
    LAUNCHES.set(0);
    app.restart_app = || {
        LAUNCHES.set(LAUNCHES.get() + 1);
        Ok(())
    };
    let _ = app.update(Message::StartInstall(version("v24.0.0")));
    let _ = app.update(Message::RestartApp);
    app
}

fn installed_24() -> Message {
    Message::OperationComplete {
        operation: Operation::Install {
            version: version("v24.0.0"),
        },
        result: Ok(()),
    }
}

#[test]
fn a_waiting_restart_happens_without_a_window_and_nothing_opens_one_after_it() {
    for can_hide_window in [true, false] {
        let _icon = TestIcon::new();
        let mut app = app_waiting_to_restart(can_hide_window);
        let _ = app.update(Message::TrayEvent(TrayMessage::HideWindow));
        assert!(!app.window.is_showing());

        let exit = app.update(installed_24());
        assert_eq!(LAUNCHES.get(), 1);
        assert!(matches!(actions(exit)[..], [Action::Exit]));

        let show = app.update(Message::TrayEvent(TrayMessage::ShowWindow));
        assert_eq!(show.units(), 0);
    }
}

#[test]
fn a_dialog_left_open_in_a_hidden_window_is_there_again_and_holds_a_restart_up() {
    for can_hide_window in [true, false] {
        let _icon = TestIcon::new();
        let mut app = app_waiting_to_restart(can_hide_window);
        let _ = app.update(Message::RequestUninstall(version("v22.3.0")));
        let _ = app.update(Message::TrayEvent(TrayMessage::HideWindow));
        let _ = app.update(installed_24());
        assert_eq!(LAUNCHES.get(), 0);

        let _ = app.update(Message::TrayEvent(TrayMessage::ShowWindow));
        assert!(app.main_state().overlay.is_some());
        let _ = app.update(Message::ConfirmRemove);
        assert_eq!(LAUNCHES.get(), 0);
        let uninstall = Operation::Uninstall {
            version: version("v22.3.0"),
        };
        finish(&mut app, uninstall, Ok(()));
        assert_eq!(LAUNCHES.get(), 1);
    }
}

#[test]
fn a_failure_nobody_could_see_holds_a_restart_up_until_the_window_has_shown_it() {
    let long = Duration::from_mins(1);
    let icon = TestIcon::new();
    let mut app = app_waiting_to_restart(false);
    let _ = app.update(Message::TrayEvent(TrayMessage::HideWindow));
    let install = Operation::Install {
        version: version("v24.0.0"),
    };
    finish(&mut app, install, Err(failure()));
    // With an icon, a tick reaches for GTK, which tests do not have.
    drop(icon);

    app.main_state_mut().notices[0].age_by(long);
    let _ = app.update(Message::Tick);
    assert_eq!(LAUNCHES.get(), 0);

    let _ = app.update(Message::TrayEvent(TrayMessage::ShowWindow));
    let _ = app.update(Message::Tick);
    assert_eq!(LAUNCHES.get(), 0);
    app.main_state_mut().notices[0].age_by(long);
    let _ = app.update(Message::Tick);
    assert_eq!(LAUNCHES.get(), 1);
}

#[test]
fn a_hidden_window_comes_back_only_when_the_tray_icon_really_goes() {
    for refused in [true, false] {
        let _icon = TestIcon::new();
        let dir = tempdir().expect("create temp dir");
        let mut app = test_app();
        app.paths.login_entry = dir.path().join("entry");
        app.settings.tray_behavior = TrayBehavior::AlwaysRunning {
            launch_at_login: true,
        };
        if refused {
            // Removing a file fails on a directory, even for root.
            std::fs::create_dir(&app.paths.login_entry).expect("create directory");
        }
        let _ = app.update(Message::TrayEvent(TrayMessage::HideWindow));

        let _ = app.update(Message::TrayBehaviorChanged(TrayBehavior::Disabled));

        assert_eq!(tray::is_tray_active(), refused);
        assert_eq!(app.window.is_showing(), !refused);
    }
}

#[test]
fn a_backend_installer_goes_on_while_the_window_is_hidden() {
    let _icon = TestIcon::new();
    let mut app = test_app();
    app.state = AppState::Onboarding(Box::default());
    for message in [
        Message::OnboardingNext,
        Message::OnboardingSelectBackend(BackendKind::Nvm),
        Message::OnboardingNext,
        Message::OnboardingInstallBackend,
        Message::OnboardingConfirmInstallBackend,
        Message::TrayEvent(TrayMessage::HideWindow),
    ] {
        let _ = app.update(message);
    }
    let install_step = |app: &Versi| match &app.state {
        AppState::Onboarding(state) => (
            matches!(state.install(), BackendInstall::Running),
            state.step(),
        ),
        other => panic!("expected Onboarding state, got {other:?}"),
    };
    assert_eq!(install_step(&app), (true, OnboardingStep::InstallBackend));

    let _ = app.update(Message::OnboardingBackendInstallResult(Ok(())));
    let _ = app.update(Message::TrayEvent(TrayMessage::ShowWindow));
    assert_eq!(install_step(&app), (false, OnboardingStep::ConfigureShell));
}

#[test]
fn a_waiting_pnpm_install_blocks_a_switch() {
    let mut app = app_on(BackendKind::Pnpm);
    let steps = ["v18.0.0", "v20.1.0"].map(|text| Operation::Install {
        version: version(text),
    });
    for step in steps {
        let _ = app.update(Message::StartInstall(step.version()));
    }
    for step in steps {
        assert_eq!(running(&app), [step]);
        assert!(!switches(&mut app));
        finish(&mut app, step, Ok(()));
    }
    assert!(switches(&mut app));
}

#[test]
fn a_failed_reload_under_a_dialog_or_menu_leaves_it_open_and_the_keys_harmless() {
    let selected = version("v20.0.0");
    for open in [
        Message::ShowVersionDetail(selected),
        Message::OpenCleanUp,
        Message::ShowContextMenu(MenuTarget::Version(selected)),
    ] {
        let mut app = app_on(BackendKind::Fnm);
        let _ = app.update(Message::SelectVersion(selected));
        let _ = app.update(Message::RefreshEnvironment);
        let _ = app.update(open);
        let _ = app.update(Message::EnvironmentLoaded {
            request_seq: 1,
            result: Err(failure()),
        });
        assert!(app.main_state().env.load.error().is_some());
        assert!(app.main_state().overlay.is_some());

        let _ = app.update(Message::Dismiss);
        assert!(app.main_state().overlay.is_none());
        let _ = app.update(Message::UninstallSelectedVersion);
        let _ = app.update(Message::ActivateSelectedVersion);
        assert_eq!(app.main_state().operation_queue.len(), 0);

        // The row is back, and with it the selection.
        let _ = app.update(Message::RefreshEnvironment);
        let _ = app.update(Message::EnvironmentLoaded {
            request_seq: 2,
            result: Ok(vec![installed("v20.0.0", false)]),
        });
        assert_eq!(app.main_state().selected_version(), Some(selected));
    }
}

#[test]
fn a_refused_tray_change_keeps_the_look_up_for_a_tray_host() {
    const LAUNCHING: TrayBehavior = TrayBehavior::AlwaysRunning {
        launch_at_login: true,
    };
    let dir = tempdir().expect("create temp dir");
    let mut app = test_app();
    app.paths.login_entry = dir.path().join("entry");
    app.settings.tray_behavior = LAUNCHING;
    let _ = app.start_tray(false);
    // Removing a file fails on a directory, even for root.
    std::fs::create_dir(&app.paths.login_entry).expect("create directory");

    let _ = app.update(Message::TrayBehaviorChanged(TrayBehavior::Disabled));
    assert_eq!(app.settings.tray_behavior, LAUNCHING);
    assert!(app.tray_host_check.is_loading());

    // The answer still counts: the missing host is reported next to the refusal.
    let _ = app.update(Message::TrayHostChecked {
        request_seq: 1,
        available: false,
        startup: false,
    });
    assert_eq!(app.main_state().notices.len(), 2);
}

#[test]
fn ticking_launch_at_login_during_the_startup_look_up_does_not_look_again() {
    let dir = tempdir().expect("create temp dir");
    let mut app = test_app();
    app.paths.login_entry = dir.path().join("entry");
    app.settings.tray_behavior = TrayBehavior::AlwaysRunning {
        launch_at_login: false,
    };
    let _ = app.start_tray(true);

    let look_up = app.update(Message::TrayBehaviorChanged(TrayBehavior::AlwaysRunning {
        launch_at_login: true,
    }));

    assert_eq!(look_up.units(), 0);
    assert!(app.settings.tray_behavior.launches_at_login());
    assert!(app.tray_host_check.is_loading());
}

fn checked(
    kind: BackendKind,
    request_seq: u64,
    results: &[(ShellType, VerificationResult)],
) -> Message {
    Message::ShellSetupChecked {
        backend: kind,
        request_seq,
        results: results.to_vec(),
    }
}

const NONE_CONFIGURED: [(ShellType, VerificationResult); 2] = [
    (ShellType::Bash, VerificationResult::NotConfigured),
    (ShellType::Zsh, VerificationResult::NotConfigured),
];

/// Onboarding on its last step with fnm, where setting up Bash runs and Zsh waits.
fn onboarding_with_writes() -> Versi {
    let mut app = test_app();
    app.state = AppState::Onboarding(Box::default());
    let _ = app.update(Message::OnboardingNext);
    let _ = app.update(Message::OnboardingSelectBackend(BackendKind::Fnm));
    let _ = app.update(Message::OnboardingNext);
    let _ = app.update(Message::OnboardingNext);
    let _ = app.update(checked(BackendKind::Fnm, 1, &NONE_CONFIGURED));
    let _ = app.update(Message::ConfigureShell(ShellType::Bash));
    let _ = app.update(Message::ConfigureShell(ShellType::Zsh));
    app
}

#[test]
fn onboarding_finishes_while_a_shell_write_waits_and_the_write_still_runs() {
    let mut app = onboarding_with_writes();
    let _ = app.update(Message::OnboardingNext);
    assert!(matches!(app.state, AppState::Onboarding(_)));

    let zsh = app.update(Message::ShellConfigWritten(Ok(())));
    assert_eq!(zsh.units(), 1);
    let _ = app.update(Message::OnboardingNext);
    assert!(matches!(app.state, AppState::Loading));

    let _ = app.update(initialized(BackendKind::Fnm));
    assert!(app.shell_writer.is_writing_for(BackendKind::Fnm));
    let _ = app.update(Message::ShellConfigWritten(Ok(())));
    assert!(!app.shell_writer.is_writing_for(BackendKind::Fnm));
}
