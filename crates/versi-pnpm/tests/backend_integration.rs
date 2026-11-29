use tempfile::tempdir;
use versi_backend::{BackendProvider, NodeVersion, VersionManager};
use versi_pnpm::{PnpmBackend, PnpmProvider};

#[tokio::test]
#[ignore = "requires a real pnpm installation and network access"]
async fn pnpm_install_and_uninstall_roundtrip() {
    if std::env::var_os("VERSI_IT_PNPM").is_none() {
        eprintln!("Skipping: set VERSI_IT_PNPM=1 to run real pnpm integration tests");
        return;
    }

    let path = PnpmProvider
        .detect()
        .await
        .path
        .expect("pnpm integration test requires an installed pnpm");

    // An isolated PNPM_HOME keeps the machine's global packages out of it.
    let temp_dir = tempdir().expect("create isolated pnpm home");
    let backend = PnpmBackend {
        path,
        home: temp_dir.path().join("pnpm"),
    };

    let version = std::env::var("VERSI_IT_NODE_VERSION").unwrap_or_else(|_| "v20.11.1".to_string());
    let expected: NodeVersion = version
        .parse()
        .expect("VERSI_IT_NODE_VERSION should be a valid Node version");

    let installed = backend.list_installed().await.expect("list installed");
    assert!(installed.is_empty(), "got: {installed:?}");

    let (progress_tx, _progress_rx) = tokio::sync::mpsc::channel(8);
    backend
        .install(&version, progress_tx)
        .await
        .expect("install requested Node version");
    let installed = backend.list_installed().await.expect("list installed");
    assert!(
        matches!(&installed[..], [only] if only.version == expected && only.is_default),
        "{version} should be the only, default version, got: {installed:?}"
    );

    backend
        .uninstall("v0.0.1")
        .await
        .expect("uninstalling another version is a no-op");
    let installed = backend.list_installed().await.expect("list installed");
    assert_eq!(installed.len(), 1, "got: {installed:?}");

    backend
        .uninstall(&version)
        .await
        .expect("uninstall test Node version");
    let installed = backend.list_installed().await.expect("list installed");
    assert!(installed.is_empty(), "got: {installed:?}");
}
