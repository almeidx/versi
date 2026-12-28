use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::{TempDir, tempdir};
use tokio::sync::mpsc;
use versi_backend::{BackendError, InstallProgress, VersionManager};
use versi_pnpm::PnpmBackend;

/// A pnpm with Node.js 22.1.0 installed globally that logs what it is asked to change.
const MOCK_PNPM: &str = r#"#!/usr/bin/env bash
log_file="$PNPM_HOME/pnpm.log"
case "$1" in
  ls)
    echo '[{"path":"/global/v11","private":true,"dependencies":{"node":{"from":"node","version":"22.1.0","path":"/global/v11/x/node_modules/node"},"wrangler":{"from":"wrangler","version":"4.0.0"}}}]'
    ;;
  remove)
    echo "$*" >> "$log_file"
    ;;
  runtime)
    echo "$*" >> "$log_file"
    if [[ "$4" == "999.0.0" ]]; then
      echo '{"time":1,"name":"pnpm","level":"error","code":"ERR_PNPM_NO_MATCH","message":"Could not find a Node.js version that satisfies 999.0.0"}' >&2
      exit 1
    fi
    if [[ "$4" == "22.3.0" ]]; then
      cat >&2 <<'OUT'
{"time":1,"name":"pnpm:fetching-progress","level":"debug","status":"started","attempt":1,"packageId":"node@runtime:22.3.0","size":null}
{"time":2,"name":"pnpm:fetching-progress","level":"debug","status":"in_progress","downloaded":100,"packageId":"node@runtime:22.3.0"}
{"time":3,"name":"pnpm:fetching-progress","level":"debug","status":"started","attempt":2,"packageId":"node@runtime:22.3.0","size":1000}
{"time":4,"name":"pnpm:fetching-progress","level":"debug","status":"in_progress","downloaded":1000,"packageId":"node@runtime:22.3.0"}
{"time":5,"name":"pnpm:progress","level":"debug","status":"fetched","packageId":"node@runtime:22.3.0"}
{"time":6,"name":"pnpm:fetching-progress","level":"debug","status":"started","attempt":1,"packageId":"other@1.0.0","size":500}
{"time":7,"name":"pnpm:fetching-progress","level":"debug","status":"in_progress","downloaded":50,"packageId":"other@1.0.0"}
{"time":8,"name":"pnpm:progress","level":"debug","status":"imported","method":"hardlink","to":"/store/node_modules/node"}
{"time":9,"name":"pnpm:fetching-progress","level":"debug","status":"in_progress","downloaded":500,"packageId":"other@1.0.0"}
{"time":10,"name":"pnpm:progress","level":"debug","status":"fetched","packageId":"other@1.0.0"}
OUT
      exit 0
    fi
    cat >&2 <<'OUT'
{"time":1,"name":"pnpm:stage","level":"debug","stage":"resolution_started"}
{"time":2,"name":"pnpm:fetching-progress","level":"debug","status":"started","attempt":1,"packageId":"node@runtime:22.2.0","size":1000}
{"time":3,"name":"pnpm:fetching-progress","level":"debug","status":"in_progress","downloaded":400,"packageId":"node@runtime:22.2.0"}
{"time":4,"name":"pnpm:progress","level":"debug","status":"fetched","packageId":"node@runtime:22.2.0"}
OUT
    ;;
  *)
    echo "unknown pnpm command: $1" >&2
    exit 127
    ;;
esac
"#;

/// Leaves the writing to `install`: a file this process has open for writing
/// is inherited by the commands other tests start meanwhile, and cannot be
/// executed until they let go of it ("Text file busy").
fn write_executable(path: &Path, content: &str) {
    let source = path.with_extension("sh");
    fs::write(&source, content).expect("write mock script");
    let status = Command::new("install")
        .args(["-m", "755"])
        .args([source.as_path(), path])
        .status()
        .expect("run install");
    assert!(status.success(), "install mock executable: {status}");
}

fn mock_backend() -> (TempDir, PnpmBackend, PathBuf) {
    let home = tempdir().expect("create mock pnpm home");
    let path = home.path().join("pnpm");
    write_executable(&path, MOCK_PNPM);

    let backend = PnpmBackend {
        path,
        home: home.path().to_path_buf(),
    };
    let log = home.path().join("pnpm.log");
    (home, backend, log)
}

#[tokio::test]
async fn uninstall_only_removes_the_version_that_is_installed() {
    let (_home, backend, log) = mock_backend();

    let installed = backend.list_installed().await.expect("list installed");
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].version.to_string(), "v22.1.0");
    assert!(installed[0].is_default);

    backend
        .uninstall("v22.0.0")
        .await
        .expect("uninstalling a version that is not installed is a no-op");
    assert!(!log.exists(), "pnpm must not be asked to remove anything");

    backend.uninstall("v22.1.0").await.expect("uninstall");
    assert_eq!(
        fs::read_to_string(&log).expect("read log"),
        "remove --global node\n"
    );
}

#[tokio::test]
async fn install_sets_the_global_runtime_and_reports_download_progress() {
    let (_home, backend, log) = mock_backend();
    let (progress_tx, mut progress_rx) = mpsc::channel(8);

    backend
        .install("v22.2.0", progress_tx)
        .await
        .expect("install");

    assert_eq!(
        fs::read_to_string(&log).expect("read log"),
        "runtime set node 22.2.0 --global --reporter ndjson\n"
    );
    assert_eq!(
        progress_rx.recv().await,
        Some(InstallProgress::Downloading {
            downloaded_bytes: 400,
            total_bytes: 1000,
        })
    );
    assert_eq!(progress_rx.recv().await, Some(InstallProgress::Extracting));
}

#[tokio::test]
async fn records_of_an_earlier_phase_do_not_move_the_install_back() {
    let (_home, backend, _log) = mock_backend();
    let (progress_tx, mut progress_rx) = mpsc::channel(16);

    backend
        .install("v22.3.0", progress_tx)
        .await
        .expect("install");

    let reported: Vec<_> = std::iter::from_fn(|| progress_rx.try_recv().ok()).collect();
    assert_eq!(
        reported,
        [
            InstallProgress::Downloading {
                downloaded_bytes: 1000,
                total_bytes: 1000,
            },
            InstallProgress::Extracting,
            InstallProgress::Configuring,
        ]
    );
}

#[tokio::test]
async fn set_default_keeps_the_installed_version_and_install_failures_carry_pnpms_message() {
    let (_home, backend, log) = mock_backend();

    backend.set_default("v22.1.0").await.expect("set default");
    assert!(
        !log.exists(),
        "the installed version is already the default"
    );

    let error = backend
        .set_default("v999.0.0")
        .await
        .expect_err("unknown version should fail");
    assert_eq!(
        error,
        BackendError::CommandFailed {
            stderr: "Could not find a Node.js version that satisfies 999.0.0".to_string(),
        }
    );
}
