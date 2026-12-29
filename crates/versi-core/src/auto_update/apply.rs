use std::path::Path;

#[cfg(any(target_os = "macos", test))]
use log::info;

use super::AutoUpdateError;

#[cfg(target_os = "macos")]
pub(super) fn apply_update(extract_dir: &Path) -> Result<(), AutoUpdateError> {
    let new_app = find_app_bundle(extract_dir)?;
    let current_bundle = current_app_bundle()?;

    info!(
        "Replacing {} with {}",
        current_bundle.display(),
        new_app.display()
    );

    BundleSwap::new(&current_bundle).replace_with(&new_app)?;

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

/// The places a bundle can be in during an update. They are siblings, so moving between them is
/// a rename and an update never leaves a partial bundle at `installed`. Versi 1.0.4 and older
/// copied straight to it; a partial bundle they left there cannot be told from a complete one.
#[cfg(any(target_os = "macos", test))]
struct BundleSwap {
    installed: std::path::PathBuf,
    /// The new bundle, possibly only partly copied.
    staged: std::path::PathBuf,
    /// The replaced bundle: the one to go back to for as long as `installed` is absent.
    old: std::path::PathBuf,
}

#[cfg(any(target_os = "macos", test))]
impl BundleSwap {
    fn new(installed: &Path) -> Self {
        Self {
            installed: installed.to_path_buf(),
            staged: installed.with_extension("app.new"),
            old: installed.with_extension("app.old"),
        }
    }

    /// On failure the previous bundle is in place again, or still at `old` if it cannot be moved.
    fn replace_with(&self, new_app: &Path) -> Result<(), AutoUpdateError> {
        self.settle()?;
        // Staging creates missing folders, so an app that was moved away has to be noticed first.
        std::fs::metadata(&self.installed).map_err(|error| self.move_aside_error(&error))?;
        self.stage(new_app)
            .and_then(|()| self.swap())
            .inspect_err(|_| {
                let _ = std::fs::remove_dir_all(&self.staged);
            })
    }

    /// Finish or undo an interrupted update, leaving only the installed bundle.
    fn settle(&self) -> Result<(), AutoUpdateError> {
        if self.installed.exists() {
            remove_leftover(&self.old)?;
        } else if self.old.exists() {
            self.restore()?;
        }
        remove_leftover(&self.staged)
    }

    /// The download may be on another volume, where a rename cannot reach.
    fn stage(&self, new_app: &Path) -> Result<(), AutoUpdateError> {
        if std::fs::rename(new_app, &self.staged).is_ok() {
            return Ok(());
        }
        copy_dir_recursive(new_app, &self.staged)
    }

    fn swap(&self) -> Result<(), AutoUpdateError> {
        std::fs::rename(&self.installed, &self.old)
            .map_err(|error| self.move_aside_error(&error))?;

        std::fs::rename(&self.staged, &self.installed).or_else(|error| {
            log::warn!("Failed to move the new app bundle into place, restoring the old: {error}");
            let context = "failed to move new app bundle into place";
            self.restore().map_err(|restore_error| {
                AutoUpdateError::io(
                    context,
                    std::io::Error::new(error.kind(), format!("{error}; {restore_error}")),
                )
            })?;
            Err(AutoUpdateError::io_with_path(
                context,
                &self.installed,
                &error,
            ))
        })
    }

    fn move_aside_error(&self, error: &std::io::Error) -> AutoUpdateError {
        AutoUpdateError::io_with_path(
            "failed to move current app bundle aside",
            &self.installed,
            error,
        )
    }

    fn restore(&self) -> Result<(), AutoUpdateError> {
        std::fs::rename(&self.old, &self.installed).map_err(|error| {
            AutoUpdateError::io_with_path("failed to restore app bundle", &self.old, &error)
        })
    }
}

#[cfg(any(target_os = "macos", test))]
fn remove_leftover(bundle: &Path) -> Result<(), AutoUpdateError> {
    match std::fs::remove_dir_all(bundle) {
        Ok(()) => {
            info!("Removed leftover app bundle: {}", bundle.display());
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(AutoUpdateError::io_with_path(
            "failed to remove leftover app bundle",
            bundle,
            &error,
        )),
    }
}

#[cfg(any(target_os = "macos", test))]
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

/// Tells the process started by [`restart_app`] that it replaces one that is still exiting.
pub const RESTARTED_ARG: &str = "--restarted";

#[cfg(target_os = "macos")]
/// Restart the current application bundle.
///
/// # Errors
/// Returns an error if the running app bundle cannot be located or reopened.
pub fn restart_app() -> Result<(), AutoUpdateError> {
    let bundle = current_app_bundle()?;
    restart_command(&bundle)
        .spawn()
        .map_err(|error| AutoUpdateError::io("failed to restart app", error))?;
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn restart_command(bundle: &Path) -> std::process::Command {
    let mut command = std::process::Command::new("open");
    command
        .arg("-n")
        .arg(bundle)
        .args(["--args", RESTARTED_ARG]);
    command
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
    restart_command(&exe)
        .spawn()
        .map_err(|error| AutoUpdateError::io("failed to restart app", error))?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub(super) fn restart_command(exe: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(exe);
    command.arg(RESTARTED_ARG);
    command
}

/// Remove what an earlier update left behind: the replaced and staged macOS bundles and the
/// temporary directories under `cache_dir`.
pub fn cleanup_leftovers(cache_dir: &Path) {
    #[cfg(target_os = "macos")]
    {
        if let Ok(bundle) = current_app_bundle()
            && let Err(error) = BundleSwap::new(&bundle).settle()
        {
            log::warn!("Failed to clean up after an app update: {error}");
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

#[cfg(test)]
mod tests {
    use std::fs::{self, Permissions};
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::PathBuf;

    use super::*;

    const EXECUTABLE: &str = "Contents/MacOS/versi";
    const INFO: &str = "Contents/Info.plist";

    struct Fixture {
        temp: tempfile::TempDir,
        swap: BundleSwap,
        new_app: PathBuf,
    }

    impl Fixture {
        /// "old" is installed and "new" is unpacked, ready to replace it.
        fn new() -> Self {
            let temp = tempfile::tempdir().unwrap();
            let swap = BundleSwap::new(&temp.path().join("Applications/Versi.app"));
            let new_app = temp.path().join("extracted/Versi.app");
            write_bundle(&swap.installed, "old");
            write_bundle(&new_app, "new");
            Self {
                temp,
                swap,
                new_app,
            }
        }

        /// Replace the bundle where the new one cannot be renamed, as from another volume.
        fn replace_by_copying(&self) -> Result<(), AutoUpdateError> {
            let extracted = self.new_app.parent().unwrap();
            fs::set_permissions(extracted, Permissions::from_mode(0o555)).unwrap();
            let result = self.swap.replace_with(&self.new_app);
            fs::set_permissions(extracted, Permissions::from_mode(0o755)).unwrap();
            assert!(self.new_app.exists(), "the bundle was renamed, not copied");
            result
        }

        #[track_caller]
        fn assert_only_installed(&self, version: &str) {
            let bundles: Vec<_> = fs::read_dir(self.temp.path().join("Applications"))
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect();
            assert_eq!(bundles, ["Versi.app"]);
            for file in [EXECUTABLE, INFO] {
                let content = fs::read_to_string(self.swap.installed.join(file));
                assert_eq!(content.ok().as_deref(), Some(version), "{file}");
            }
            let executable = fs::metadata(self.swap.installed.join(EXECUTABLE)).unwrap();
            assert_eq!(executable.permissions().mode() & 0o777, 0o755);
        }
    }

    fn write_bundle(bundle: &Path, version: &str) {
        fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        fs::write(bundle.join(INFO), version).unwrap();
        fs::write(bundle.join(EXECUTABLE), version).unwrap();
        fs::set_permissions(bundle.join(EXECUTABLE), Permissions::from_mode(0o755)).unwrap();
    }

    fn write_partial_bundle(bundle: &Path) {
        fs::create_dir_all(bundle.join("Contents")).unwrap();
        fs::write(bundle.join(INFO), "new").unwrap();
    }

    #[test]
    fn an_update_leaves_only_the_new_bundle_after_the_next_start() {
        let renamed = Fixture::new();
        renamed.swap.replace_with(&renamed.new_app).unwrap();
        renamed.swap.settle().unwrap();
        renamed.assert_only_installed("new");

        let copied = Fixture::new();
        copied.replace_by_copying().unwrap();
        copied.swap.settle().unwrap();
        copied.assert_only_installed("new");
    }

    #[test]
    fn a_failed_copy_keeps_the_installed_bundle() {
        let fixture = Fixture::new();
        symlink("missing", fixture.new_app.join("Contents/broken")).unwrap();

        assert!(fixture.replace_by_copying().is_err());

        fixture.assert_only_installed("old");
    }

    #[test]
    fn a_failed_swap_puts_the_old_bundle_back() {
        let fixture = Fixture::new();

        // Nothing is staged, so only the second rename fails.
        assert!(fixture.swap.swap().is_err());

        fixture.assert_only_installed("old");
    }

    #[test]
    fn a_retry_keeps_the_only_complete_bundle() {
        let fixture = Fixture::new();
        fs::rename(&fixture.swap.installed, &fixture.swap.old).unwrap();
        symlink("missing", fixture.new_app.join("Contents/broken")).unwrap();

        assert!(fixture.replace_by_copying().is_err());

        fixture.assert_only_installed("old");
    }

    #[test]
    fn an_update_of_an_app_that_was_moved_away_names_the_missing_app() {
        let fixture = Fixture::new();
        let applications = fixture.temp.path().join("Applications");
        fs::rename(&applications, fixture.temp.path().join("Moved")).unwrap();

        let error = fixture.swap.replace_with(&fixture.new_app).unwrap_err();

        let missing = format!("{}: ", fixture.swap.installed.display());
        assert!(error.to_string().contains(&missing), "{error}");
        assert!(!applications.exists(), "the folder was recreated");
    }

    #[test]
    fn an_interrupted_update_is_undone() {
        let staging = Fixture::new();
        write_partial_bundle(&staging.swap.staged);
        staging.swap.settle().unwrap();
        staging.assert_only_installed("old");

        let between_renames = Fixture::new();
        write_bundle(&between_renames.swap.staged, "new");
        fs::rename(&between_renames.swap.installed, &between_renames.swap.old).unwrap();
        between_renames.swap.settle().unwrap();
        between_renames.assert_only_installed("old");
    }
}
