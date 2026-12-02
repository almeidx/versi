use std::path::Path;

#[cfg(target_os = "macos")]
use log::info;

use super::AutoUpdateError;

#[cfg(target_os = "macos")]
pub(super) fn apply_update(extract_dir: &Path) -> Result<(), AutoUpdateError> {
    let new_app = find_app_bundle(extract_dir)?;
    let current_bundle = current_app_bundle()?;
    let old_bundle = current_bundle.with_extension("app.old");

    info!(
        "Replacing {} with {}",
        current_bundle.display(),
        new_app.display()
    );

    if old_bundle.exists() {
        std::fs::remove_dir_all(&old_bundle).map_err(|error| {
            AutoUpdateError::io_with_path("failed to remove old backup", &old_bundle, &error)
        })?;
    }

    std::fs::rename(&current_bundle, &old_bundle).map_err(|error| {
        AutoUpdateError::io_with_path(
            "failed to move current app bundle aside",
            &current_bundle,
            &error,
        )
    })?;

    match move_dir(&new_app, &current_bundle) {
        Ok(()) => {}
        Err(e) => {
            log::warn!("Apply failed, restoring backup: {e}");
            let _ = std::fs::rename(&old_bundle, &current_bundle);
            return Err(e);
        }
    }

    let _ = std::process::Command::new("xattr")
        .args(["-cr", &current_bundle.to_string_lossy()])
        .output();

    info!("macOS update applied successfully");
    Ok(())
}

#[cfg(target_os = "macos")]
fn find_app_bundle(dir: &Path) -> Result<std::path::PathBuf, AutoUpdateError> {
    for entry in std::fs::read_dir(dir)
        .map_err(|error| AutoUpdateError::io_with_path("failed to read extract dir", dir, &error))?
    {
        let entry = entry.map_err(|error| {
            AutoUpdateError::io("failed to read extract directory entry", error)
        })?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("app") && path.is_dir() {
            return Ok(path);
        }
    }
    Err(AutoUpdateError::Invalid(
        "No .app bundle found in extracted archive".to_string(),
    ))
}

#[cfg(target_os = "macos")]
pub(super) fn current_app_bundle() -> Result<std::path::PathBuf, AutoUpdateError> {
    let exe = std::env::current_exe()
        .map_err(|error| AutoUpdateError::io("failed to get current executable", error))?;
    let mut path = exe.as_path();
    loop {
        if path.extension().and_then(|e| e.to_str()) == Some("app") {
            return Ok(path.to_path_buf());
        }
        path = path.parent().ok_or_else(|| {
            AutoUpdateError::Invalid("Current executable is not inside a .app bundle".to_string())
        })?;
    }
}

#[cfg(target_os = "macos")]
fn move_dir(src: &Path, dest: &Path) -> Result<(), AutoUpdateError> {
    if std::fs::rename(src, dest).is_ok() {
        return Ok(());
    }

    copy_dir_recursive(src, dest)?;
    std::fs::remove_dir_all(src).map_err(|error| {
        AutoUpdateError::io_with_path("failed to clean up source directory", src, &error)
    })?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn copy_dir_recursive(src: &Path, dest: &Path) -> Result<(), AutoUpdateError> {
    std::fs::create_dir_all(dest).map_err(|error| {
        AutoUpdateError::io_with_path("failed to create directory", dest, &error)
    })?;

    for entry in std::fs::read_dir(src)
        .map_err(|error| AutoUpdateError::io_with_path("failed to read directory", src, &error))?
    {
        let entry =
            entry.map_err(|error| AutoUpdateError::io("failed to read directory entry", error))?;
        let src_path = entry.path();
        let dest_path = dest.join(entry.file_name());

        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dest_path)?;
        } else {
            std::fs::copy(&src_path, &dest_path).map_err(|error| {
                AutoUpdateError::io(
                    "failed to copy file during update apply",
                    std::io::Error::new(
                        error.kind(),
                        format!("{} -> {}: {error}", src_path.display(), dest_path.display()),
                    ),
                )
            })?;
        }
    }
    Ok(())
}

/// The package manager owns the installed files on Linux, and no release has a download for it
/// that would get this far.
#[cfg(target_os = "linux")]
pub(super) fn apply_update(_extract_dir: &Path) -> Result<(), AutoUpdateError> {
    Err(AutoUpdateError::Invalid(
        "Versi is updated through the package manager on Linux".to_string(),
    ))
}

#[cfg(target_os = "macos")]
/// Restart the current application bundle.
///
/// # Errors
/// Returns an error if the running app bundle cannot be located or reopened.
pub fn restart_app() -> Result<(), AutoUpdateError> {
    let bundle = current_app_bundle()?;
    std::process::Command::new("open")
        .args(["-n", &bundle.to_string_lossy()])
        .spawn()
        .map_err(|error| AutoUpdateError::io("failed to restart app", error))?;
    Ok(())
}

#[cfg(target_os = "linux")]
/// Restart the current executable.
///
/// # Errors
/// Returns an error if the current executable path cannot be resolved or a new
/// process cannot be spawned.
pub fn restart_app() -> Result<(), AutoUpdateError> {
    let exe = std::env::current_exe()
        .map_err(|error| AutoUpdateError::io("failed to get current executable", error))?;
    std::process::Command::new(exe)
        .spawn()
        .map_err(|error| AutoUpdateError::io("failed to restart app", error))?;
    Ok(())
}

/// Remove what an earlier update left behind: the replaced macOS bundle and the temporary
/// directories under `cache_dir`.
pub fn cleanup_leftovers(cache_dir: &Path) {
    #[cfg(target_os = "macos")]
    {
        if let Ok(bundle) = current_app_bundle() {
            let old = bundle.with_extension("app.old");
            if old.exists() {
                info!("Cleaning up old app bundle: {}", old.display());
                let _ = std::fs::remove_dir_all(&old);
            }
        }
    }

    if let Ok(entries) = std::fs::read_dir(cache_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let is_leftover = entry
                .file_name()
                .to_string_lossy()
                .starts_with(super::TEMP_DIR_PREFIX);
            if path.is_dir() && is_leftover {
                log::debug!("Cleaning up update temp dir: {}", path.display());
                let _ = std::fs::remove_dir_all(&path);
            }
        }
    }
}
