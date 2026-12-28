use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::{TempDir, tempdir};
use tokio::sync::mpsc;
use versi_backend::{BackendError, InstallProgress, VersionManager};
use versi_fnm::FnmBackend;

const MOCK_FNM: &str = r#"#!/usr/bin/env bash
set -euo pipefail
log_file="$(dirname "$0")/fnm.log"
cmd="${1:-}"
case "$cmd" in
  list)
    cat <<'OUT'
* v20.11.0 default
* v18.19.1
* system
OUT
    ;;
  list-remote)
    cat <<'OUT'
v22.1.0
v20.11.1 (Iron)
OUT
    ;;
  install)
    version="${2:-}"
    if [[ "$version" == "fail" ]]; then
      echo "install failed intentionally" >&2
      exit 17
    fi
    if [[ "$version" == "v20.11.2" ]]; then
      echo "00:00:01  2.00 KiB/2.00 KiB (4.00 KiB/s, 0s)" >&2
      echo "00:00:00  1.00 KiB/4.00 KiB (4.00 KiB/s, 1s)" >&2
    fi
    echo "install $version" >> "$log_file"
    ;;
  uninstall)
    echo "uninstall ${2:-}" >> "$log_file"
    ;;
  default)
    echo "default ${2:-}" >> "$log_file"
    ;;
  *)
    echo "unknown command: $*" >&2
    exit 1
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

/// A backend driving the mock `fnm`, plus the log its commands append to.
fn mock_backend() -> (TempDir, FnmBackend, PathBuf) {
    let temp_dir = tempdir().expect("create temp dir");
    let fnm_path = temp_dir.path().join("fnm");
    let log_path = temp_dir.path().join("fnm.log");
    write_executable(&fnm_path, MOCK_FNM);

    let backend = FnmBackend {
        path: fnm_path,
        data_dir: None,
    };
    (temp_dir, backend, log_path)
}

#[tokio::test]
async fn fnm_backend_executes_mock_commands_and_parses_output() {
    let (_temp_dir, backend, log_path) = mock_backend();

    let installed = backend.list_installed().await.expect("list installed");
    assert_eq!(installed.len(), 2);
    assert!(installed[0].is_default);
    assert_eq!(installed[0].version.to_string(), "v20.11.0");
    assert_eq!(installed[1].version.to_string(), "v18.19.1");

    let remote = backend.list_remote().await.expect("list remote");
    assert_eq!(remote.len(), 2);
    assert_eq!(remote[0].version.to_string(), "v22.1.0");
    assert_eq!(remote[1].lts_codename.as_deref(), Some("Iron"));

    let (progress_tx, _progress_rx) = mpsc::channel(8);
    backend
        .install("v20.11.1", progress_tx)
        .await
        .expect("install");
    backend.uninstall("v18.19.1").await.expect("uninstall");
    backend.set_default("v20.11.1").await.expect("set default");

    let log = fs::read_to_string(log_path).expect("read command log");
    assert_eq!(
        log,
        "install v20.11.1\nuninstall v18.19.1\ndefault v20.11.1\n"
    );
}

#[tokio::test]
async fn a_download_line_after_extraction_started_does_not_move_the_install_back() {
    let (_temp_dir, backend, _log_path) = mock_backend();
    let (progress_tx, mut progress_rx) = mpsc::channel(8);

    backend
        .install("v20.11.2", progress_tx)
        .await
        .expect("install");

    let reported: Vec<_> = std::iter::from_fn(|| progress_rx.try_recv().ok()).collect();
    assert_eq!(
        reported,
        [
            InstallProgress::Downloading {
                downloaded_bytes: 2048,
                total_bytes: 2048,
            },
            InstallProgress::Extracting,
            InstallProgress::Configuring,
        ]
    );
}

#[tokio::test]
async fn fnm_backend_surfaces_command_failures() {
    let (_temp_dir, backend, _log_path) = mock_backend();

    let (progress_tx, _progress_rx) = mpsc::channel(8);
    let result = backend.install("fail", progress_tx).await;

    assert_eq!(
        result,
        Err(BackendError::CommandFailed {
            stderr: "install failed intentionally".to_string()
        })
    );
}
