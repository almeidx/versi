use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Replaces `path` with `data` through a temporary file and a rename, so a crash never leaves
/// a partial file. Creates the directory when it is missing.
pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("path has no parent directory"))?;
    std::fs::create_dir_all(parent)?;

    let mut tmp_path = path.as_os_str().to_owned();
    tmp_path.push(format!(".tmp-{}", std::process::id()));

    let written = File::create(&tmp_path)
        .and_then(|mut file| {
            file.write_all(data)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&tmp_path, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    } else if let Ok(directory) = File::open(parent) {
        let _ = directory.sync_all();
    }
    written
}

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
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => log::warn!(
            "Failed to quarantine invalid file {}: {error}",
            path.display()
        ),
    }
}
