#![cfg(unix)]

use std::fs;
use std::path::Path;

use tempfile::tempdir;
use versi_backend::{BackendError, BackendProvider, NodeVersion, VersionManager};
use versi_nvm::{NvmBackend, NvmProvider};

fn copy_recursive(source: &Path, target: &Path) {
    if source.is_dir() {
        fs::create_dir_all(target).expect("create target directory");
        for entry in fs::read_dir(source).expect("read source directory") {
            let entry = entry.expect("read source directory entry");
            copy_recursive(&entry.path(), &target.join(entry.file_name()));
        }
    } else {
        fs::copy(source, target).expect("copy nvm file");
    }
}

/// nvm refuses to uninstall the active version, which a fresh shell makes the
/// default one; point the default elsewhere and retry.
async fn uninstall_version(backend: &NvmBackend, version: &str) -> Result<(), BackendError> {
    match backend.uninstall(version).await {
        Err(BackendError::CommandFailed { stderr })
            if stderr.contains("currently-active node version") =>
        {
            let _ = backend.set_default("system").await;
            backend.uninstall(version).await
        }
        result => result,
    }
}

#[tokio::test]
#[ignore = "requires a real nvm installation and network access"]
async fn nvm_install_set_default_and_uninstall_roundtrip() {
    if std::env::var_os("VERSI_IT_NVM").is_none() {
        eprintln!("Skipping: set VERSI_IT_NVM=1 to run real nvm integration tests");
        return;
    }

    let source_nvm_dir = NvmProvider
        .detect()
        .await
        .data_dir
        .expect("nvm integration test requires a Unix-style NVM_DIR");

    // nvm requires its scripts and helper binaries. Copy only required entries.
    let temp_dir = tempdir().expect("create isolated nvm dir");
    let nvm_dir = temp_dir.path().join(".nvm");
    fs::create_dir_all(&nvm_dir).expect("create isolated nvm directory");
    for name in ["nvm.sh", "nvm-exec", "bash_completion", "alias"] {
        let source = source_nvm_dir.join(name);
        if source.exists() {
            copy_recursive(&source, &nvm_dir.join(name));
        }
    }
    let backend = NvmBackend::Unix { nvm_dir };

    let version = std::env::var("VERSI_IT_NODE_VERSION").unwrap_or_else(|_| "v20.11.1".to_string());
    let expected: NodeVersion = version
        .parse()
        .expect("VERSI_IT_NODE_VERSION should be a valid Node version");

    let (progress_tx, _progress_rx) = tokio::sync::mpsc::channel(8);
    backend
        .install(&version, progress_tx)
        .await
        .expect("install requested Node version");
    let installed = backend.list_installed().await.expect("list installed");
    assert!(
        installed.iter().any(|v| v.version == expected),
        "installed versions should include {version}, got: {installed:?}"
    );

    backend
        .set_default(&version)
        .await
        .expect("set installed version as default");
    let installed = backend.list_installed().await.expect("list installed");
    assert!(
        installed
            .iter()
            .any(|v| v.version == expected && v.is_default),
        "{version} should be the default version, got: {installed:?}"
    );

    uninstall_version(&backend, &version)
        .await
        .expect("uninstall test Node version");
    let installed = backend.list_installed().await.expect("list installed");
    assert!(
        !installed.iter().any(|v| v.version == expected),
        "version should be removed after uninstall, got: {installed:?}"
    );
}
