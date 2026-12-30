use std::fs;
use std::path::PathBuf;

use tempfile::{TempDir, tempdir};
use tokio::sync::mpsc;
use versi_backend::{BackendError, VersionManager};
use versi_nvm::NvmBackend;

const MOCK_NVM_SH: &str = r#"#!/usr/bin/env bash
nvm() {
  local log_file="$NVM_DIR/nvm.log"
  local cmd="${1:-}"
  shift || true
  case "$cmd" in
    list)
      cat <<'OUT'
->     v20.11.0
       v18.19.1
default -> 20 (-> v20.11.0)
OUT
      ;;
    ls-remote)
      cat <<'OUT'
        v22.1.0
        v20.11.1   (Latest LTS: Iron)
OUT
      ;;
    alias)
      if [[ "${2:-}" == --* && -e "$NVM_DIR/before-0.41" ]]; then
        echo "Unsupported option \"$2\"." >&2
        return 55
      fi
      if [[ "${1:-}" == "default" && -n "${2:-}" ]]; then
        shift
        echo "alias default $*" >> "$log_file"
        return 0
      fi
      echo "unsupported alias invocation" >&2
      return 1
      ;;
    install)
      if [[ "${1:-}" == "fail" ]]; then
        echo "install failed intentionally" >&2
        return 42
      fi
      echo "install $1" >> "$log_file"
      ;;
    uninstall)
      echo "uninstall $1" >> "$log_file"
      ;;
    *)
      echo "unknown nvm command: $cmd" >&2
      return 127
      ;;
  esac
}
"#;

/// A backend sourcing the mock `nvm.sh`, plus the log its commands append to.
fn mock_backend() -> (TempDir, NvmBackend, PathBuf) {
    let nvm_dir = tempdir().expect("create mock nvm dir");
    fs::write(nvm_dir.path().join("nvm.sh"), MOCK_NVM_SH).expect("write mock nvm script");
    let log_path = nvm_dir.path().join("nvm.log");
    let backend = NvmBackend {
        nvm_dir: nvm_dir.path().to_path_buf(),
    };

    (nvm_dir, backend, log_path)
}

#[tokio::test]
async fn nvm_backend_executes_mock_commands_and_parses_output() {
    let (_nvm_dir, backend, log_path) = mock_backend();

    let installed = backend.list_installed().await.expect("list installed");
    assert_eq!(installed.len(), 2);
    assert_eq!(installed[0].version.to_string(), "v20.11.0");
    assert!(installed[0].is_default);

    let remote = backend.list_remote().await.expect("list remote");
    assert_eq!(remote.len(), 2);
    assert_eq!(remote[0].version.to_string(), "v22.1.0");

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
        "install v20.11.1\nuninstall v18.19.1\nalias default v20.11.1\n"
    );
}

#[tokio::test]
async fn an_alpha_default_asks_nvm_to_resolve_alphas_where_nvm_can() {
    let alpha = "v27.0.0-alpha.0.6.0";
    let (nvm_dir, backend, log_path) = mock_backend();

    backend.set_default(alpha).await.expect("set default");
    fs::write(nvm_dir.path().join("before-0.41"), "").expect("mark the mock as an old nvm");
    backend.set_default(alpha).await.expect("set default");

    let log = fs::read_to_string(log_path).expect("read command log");
    assert_eq!(
        log,
        format!("alias default --only=alpha {alpha}\nalias default {alpha}\n")
    );
}

#[tokio::test]
async fn nvm_backend_surfaces_command_failures() {
    let (_nvm_dir, backend, _log_path) = mock_backend();

    let (progress_tx, _progress_rx) = mpsc::channel(8);
    let result = backend.install("fail", progress_tx).await;

    assert_eq!(
        result,
        Err(BackendError::CommandFailed {
            stderr: "install failed intentionally".to_string()
        })
    );
}
