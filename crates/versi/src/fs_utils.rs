use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Moves an unreadable file aside as `<name>.corrupt-<unix time>` so a fresh one can replace it.
pub(crate) fn quarantine_invalid_file(path: &Path) {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let mut backup_path = path.as_os_str().to_owned();
    backup_path.push(format!(".corrupt-{timestamp}"));

    match std::fs::rename(path, &backup_path) {
        Ok(()) => log::warn!(
            "Quarantined invalid file {} to {}",
            path.display(),
            Path::new(&backup_path).display()
        ),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => log::warn!(
            "Failed to quarantine invalid file {}: {error}",
            path.display()
        ),
    }
}
