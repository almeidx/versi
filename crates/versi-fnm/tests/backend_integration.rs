use tempfile::tempdir;
use versi_backend::{BackendProvider, NodeVersion, VersionManager};
use versi_fnm::{FnmBackend, FnmProvider};

#[tokio::test]
#[ignore = "requires a real fnm installation and network access"]
async fn fnm_install_set_default_and_uninstall_roundtrip() {
    if std::env::var_os("VERSI_IT_FNM").is_none() {
        eprintln!("Skipping: set VERSI_IT_FNM=1 to run real fnm integration tests");
        return;
    }

    let fnm_path = FnmProvider
        .detect()
        .await
        .path
        .expect("fnm integration test requires fnm to be installed");

    let version = std::env::var("VERSI_IT_NODE_VERSION").unwrap_or_else(|_| "v20.11.1".to_string());
    let expected: NodeVersion = version
        .parse()
        .expect("VERSI_IT_NODE_VERSION should be a valid Node version");

    let temp_dir = tempdir().expect("create isolated fnm dir");
    let backend = FnmBackend::new(fnm_path, Some(temp_dir.path().to_path_buf()));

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

    backend
        .uninstall(&version)
        .await
        .expect("uninstall test Node version");
    let installed = backend.list_installed().await.expect("list installed");
    assert!(
        !installed.iter().any(|v| v.version == expected),
        "version should be removed after uninstall, got: {installed:?}"
    );
}
