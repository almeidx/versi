use std::collections::HashMap;
use std::num::NonZeroU64;
use std::path::PathBuf;
use std::process::Stdio;

use async_trait::async_trait;
use log::{debug, info};
use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;

use versi_backend::{
    BackendError, InstallProgress, InstalledVersion, NodeVersion, RemoteVersion, ShellType,
    VersionManager, command_output_to_result,
};

use crate::detection::{find_pnpm, pnpm_home};
use crate::remote::fetch_remote_versions;

/// A pnpm installation whose global packages live in `home`.
#[derive(Debug, Clone)]
pub struct PnpmBackend {
    /// The pnpm binary.
    pub path: PathBuf,
    /// `PNPM_HOME`; the global Node.js is linked into its `bin` directory.
    pub home: PathBuf,
}

impl PnpmBackend {
    /// Every pnpm found, the one on `PATH` first.
    pub fn find_all() -> impl Iterator<Item = Self> {
        let home = pnpm_home();
        find_pnpm(home.as_deref())
            .into_iter()
            .map(move |path| Self {
                path,
                home: home.clone().unwrap_or_default(),
            })
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(&self.path);
        cmd.args(args)
            .env("PNPM_HOME", &self.home)
            .env("NO_COLOR", "1")
            .kill_on_drop(true);

        // pnpm refuses to change global packages unless its bin directory is on
        // PATH, and a desktop-launched process does not get the shell's PATH.
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        let entries =
            std::iter::once(self.home.join("bin")).chain(std::env::split_paths(&inherited));
        if let Ok(path) = std::env::join_paths(entries) {
            cmd.env("PATH", path);
        }
        cmd
    }

    async fn execute(&self, args: &[&str]) -> Result<String, BackendError> {
        debug!("Executing pnpm {}", args.join(" "));
        let output = self.command(args).output().await?;
        command_output_to_result(&output)
    }

    /// The version of the global `node` package, if there is one.
    async fn global_node(&self) -> Result<Option<NodeVersion>, BackendError> {
        let output = self.execute(&["ls", "--global", "--json"]).await?;
        parse_global_node(&output)
    }
}

#[derive(Deserialize)]
struct GlobalProject {
    #[serde(default)]
    dependencies: HashMap<String, GlobalPackage>,
}

#[derive(Deserialize)]
struct GlobalPackage {
    version: String,
}

/// Read the `node` package out of `pnpm ls --global --json`. Versions Versi
/// has no model for (nightlies, release candidates) read as not installed.
fn parse_global_node(output: &str) -> Result<Option<NodeVersion>, BackendError> {
    let projects: Vec<GlobalProject> =
        serde_json::from_str(output).map_err(|error| BackendError::CommandFailed {
            stderr: format!("unexpected output from pnpm ls: {error}"),
        })?;

    Ok(projects
        .iter()
        .find_map(|project| project.dependencies.get("node"))
        .and_then(|node| {
            node.version
                .parse()
                .inspect_err(|error| debug!("Ignoring global Node.js version: {error}"))
                .ok()
        }))
}

/// One record of `--reporter ndjson`.
#[derive(Deserialize)]
struct LogRecord {
    name: String,
    level: Option<String>,
    status: Option<String>,
    size: Option<u64>,
    downloaded: Option<u64>,
    message: Option<String>,
}

/// How far an install has come. A failed download may start over; once the
/// package is fetched, the phase only moves forward.
#[derive(Clone, Copy, Default)]
enum InstallPhase {
    /// No download has started, or its size is unknown.
    #[default]
    Starting,
    Downloading {
        total_bytes: NonZeroU64,
    },
    Extracting,
    Configuring,
}

/// Follows the ndjson log of an install: download progress while it runs,
/// and the error messages to report if it fails.
#[derive(Default)]
struct InstallLog {
    phase: InstallPhase,
    errors: Vec<String>,
}

impl InstallLog {
    fn read(&mut self, line: &str) -> Option<InstallProgress> {
        let Ok(record) = serde_json::from_str::<LogRecord>(line) else {
            // Not a log record: keep it, it may be the only explanation of a failure.
            if !line.trim().is_empty() {
                self.errors.push(line.trim().to_string());
            }
            return None;
        };
        if record.level.as_deref() == Some("error") {
            self.errors.extend(record.message);
            return None;
        }

        match (record.name.as_str(), record.status.as_deref(), self.phase) {
            // Every attempt starts the download over.
            (
                "pnpm:fetching-progress",
                Some("started"),
                InstallPhase::Starting | InstallPhase::Downloading { .. },
            ) => {
                self.phase = record
                    .size
                    .and_then(NonZeroU64::new)
                    .map_or(InstallPhase::Starting, |total_bytes| {
                        InstallPhase::Downloading { total_bytes }
                    });
                None
            }
            (
                "pnpm:fetching-progress",
                Some("in_progress"),
                InstallPhase::Downloading { total_bytes },
            ) => Some(InstallProgress::Downloading {
                downloaded_bytes: record.downloaded?.min(total_bytes.get()),
                total_bytes: total_bytes.get(),
            }),
            (
                "pnpm:progress",
                Some("fetched"),
                InstallPhase::Starting | InstallPhase::Downloading { .. },
            ) => {
                self.phase = InstallPhase::Extracting;
                Some(InstallProgress::Extracting)
            }
            (
                "pnpm:progress",
                Some("imported"),
                InstallPhase::Starting
                | InstallPhase::Downloading { .. }
                | InstallPhase::Extracting,
            ) => {
                self.phase = InstallPhase::Configuring;
                Some(InstallProgress::Configuring)
            }
            _ => None,
        }
    }
}

#[async_trait]
impl VersionManager for PnpmBackend {
    fn single_version(&self) -> bool {
        true
    }

    async fn list_installed(&self) -> Result<Vec<InstalledVersion>, BackendError> {
        debug!("pnpm: reading the global Node.js version");
        Ok(self
            .global_node()
            .await?
            .map(|version| InstalledVersion {
                version,
                is_default: true,
            })
            .into_iter()
            .collect())
    }

    async fn list_remote(&self) -> Result<Vec<RemoteVersion>, BackendError> {
        debug!("pnpm: listing remote versions");
        fetch_remote_versions().await
    }

    /// Replaces the global Node.js with `version`.
    async fn install(
        &self,
        version: &str,
        progress_tx: mpsc::Sender<InstallProgress>,
    ) -> Result<(), BackendError> {
        let version = version.trim_start_matches('v');
        info!("pnpm: setting the global Node.js to {version}");

        let mut child = self
            .command(&[
                "runtime",
                "set",
                "node",
                version,
                "--global",
                "--reporter",
                "ndjson",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut lines = BufReader::new(child.stderr.take().expect("stderr is piped")).lines();

        let mut log = InstallLog::default();
        while let Some(line) = lines.next_line().await? {
            if let Some(progress) = log.read(&line) {
                let _ = progress_tx.try_send(progress);
            }
        }

        if child.wait().await?.success() {
            Ok(())
        } else {
            Err(BackendError::CommandFailed {
                stderr: log.errors.join("\n"),
            })
        }
    }

    /// pnpm removes the global Node.js by package name, not by version, so
    /// this only acts when `version` is the one installed. A queued "remove
    /// the old version" must not take the version that replaced it.
    async fn uninstall(&self, version: &str) -> Result<(), BackendError> {
        let installed = self.global_node().await?;
        if installed.is_none() || installed != version.parse().ok() {
            debug!("pnpm: {version} is not the global Node.js ({installed:?}), nothing to remove");
            return Ok(());
        }

        info!("pnpm: removing the global Node.js {version}");
        self.execute(&["remove", "--global", "node"]).await?;
        Ok(())
    }

    /// The global Node.js is the default; making another version the default
    /// installs it.
    async fn set_default(&self, version: &str) -> Result<(), BackendError> {
        let installed = self.global_node().await?;
        if installed.is_some() && installed == version.parse().ok() {
            return Ok(());
        }
        let (progress_tx, _progress_rx) = mpsc::channel(1);
        self.install(version, progress_tx).await
    }

    fn shell_config_marker(&self) -> &'static str {
        "PNPM_HOME"
    }

    /// Puts pnpm's bin directory, where the global Node.js is linked, on `PATH`.
    fn shell_init_command(&self, shell: ShellType) -> Option<String> {
        let home = self.home.display();
        Some(match shell {
            ShellType::Bash | ShellType::Zsh => format!(
                "export PNPM_HOME=\"{home}\" && case \":$PATH:\" in *\":$PNPM_HOME/bin:\"*) ;; *) export PATH=\"$PNPM_HOME/bin:$PATH\" ;; esac"
            ),
            ShellType::Fish => {
                format!("set -gx PNPM_HOME \"{home}\"; and fish_add_path --path \"$PNPM_HOME/bin\"")
            }
        })
    }
}
