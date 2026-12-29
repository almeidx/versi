use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use simplelog::{CombinedLogger, ConfigBuilder, LevelFilter, SharedLogger, WriteLogger};

const MAX_LOG_SIZE: u64 = 5 * 1024 * 1024;

/// Log file that is recreated if it is deleted while the app runs.
struct LogFile {
    path: PathBuf,
    file: File,
}

impl LogFile {
    fn open(path: PathBuf) -> io::Result<Self> {
        let file = Self::open_append(&path)?;
        Ok(Self { path, file })
    }

    fn open_append(path: &Path) -> io::Result<File> {
        File::options().create(true).append(true).open(path)
    }
}

impl Write for LogFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !self.path.exists() {
            self.file = Self::open_append(&self.path)?;
        }
        self.file.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

/// Drops the older half of an oversized log, cutting at a line boundary.
fn trim_log_file_if_oversized(log_path: &Path, max_log_size: u64) {
    if let Ok(metadata) = std::fs::metadata(log_path)
        && metadata.len() > max_log_size
        && let Ok(contents) = std::fs::read(log_path)
    {
        let half = contents.len() / 2;
        let keep_from = contents[half..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(half, |pos| half + pos + 1);
        let _ = std::fs::write(log_path, &contents[keep_from..]);
    }
}

pub fn init_logging(log_path: &Path, debug_enabled: bool) {
    trim_log_file_if_oversized(log_path, MAX_LOG_SIZE);

    let config = ConfigBuilder::new()
        .set_time_format_rfc3339()
        .add_filter_allow_str("versi")
        .build();

    let mut loggers: Vec<Box<dyn SharedLogger>> = Vec::new();
    #[cfg(debug_assertions)]
    loggers.push(simplelog::TermLogger::new(
        LevelFilter::Debug,
        config.clone(),
        simplelog::TerminalMode::Mixed,
        simplelog::ColorChoice::Auto,
    ));
    if let Ok(file) = LogFile::open(log_path.to_path_buf()) {
        loggers.push(WriteLogger::new(LevelFilter::Debug, config, file));
    }
    let _ = CombinedLogger::init(loggers);

    set_logging_enabled(debug_enabled);

    log::info!(
        "Debug logging initialized, log file: {}",
        log_path.display()
    );
}

/// Records why Versi could not start, whether or not debug logging is on: a desktop launch shows
/// no stderr. Only appends, as the instance that holds the lock may be writing to the same log.
pub fn append_error(log_path: &Path, message: &str) {
    let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    if let Ok(mut file) = LogFile::open_append(log_path) {
        let _ = file.write_all(format!("{now} [ERROR] {message}\n").as_bytes());
    }
}

pub fn set_logging_enabled(enabled: bool) {
    log::set_max_level(if enabled {
        LevelFilter::Debug
    } else {
        LevelFilter::Off
    });
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::{LogFile, append_error, trim_log_file_if_oversized};

    #[test]
    fn log_file_is_recreated_after_deletion() {
        let temp_dir = tempfile::tempdir().unwrap();
        let log_path = temp_dir.path().join("debug.log");
        let mut log_file = LogFile::open(log_path.clone()).unwrap();

        log_file.write_all(b"first line\n").unwrap();
        std::fs::remove_file(&log_path).unwrap();
        log_file.write_all(b"second line\n").unwrap();

        assert_eq!(std::fs::read_to_string(&log_path).unwrap(), "second line\n");
    }

    #[test]
    fn a_failed_start_adds_to_the_log_of_the_running_instance() {
        let temp_dir = tempfile::tempdir().unwrap();
        let log_path = temp_dir.path().join("debug.log");
        let mut running = LogFile::open(log_path.clone()).unwrap();

        running.write_all(b"before\n").unwrap();
        append_error(&log_path, "no lock");
        running.write_all(b"after\n").unwrap();

        let log = std::fs::read_to_string(&log_path).unwrap();
        let lines: Vec<_> = log.lines().collect();
        assert!(
            matches!(lines[..], ["before", error, "after"] if error.ends_with("no lock")),
            "{log}"
        );
    }

    #[test]
    fn oversized_log_keeps_only_whole_recent_lines() {
        let temp_dir = tempfile::tempdir().unwrap();
        let log_path = temp_dir.path().join("debug.log");
        std::fs::write(&log_path, "line-1\nline-2\nline-3\nline-4\nline-5\n").unwrap();

        trim_log_file_if_oversized(&log_path, 10);

        assert_eq!(
            std::fs::read_to_string(&log_path).unwrap(),
            "line-4\nline-5\n"
        );
    }
}
