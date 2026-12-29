use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine;
use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};
use serde::Deserialize;
use tokio::process::{Child, Command};

use crate::error::BackendError;

/// How long an installer that has to end may take to clean up.
const CLEANUP_GRACE: Duration = Duration::from_secs(1);

#[derive(Deserialize)]
struct LatestRelease {
    tag_name: String,
}

#[derive(Deserialize)]
struct FileContent {
    content: Option<String>,
}

async fn github_json<T: serde::de::DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
) -> Result<T, reqwest::Error> {
    client
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
}

/// Fetch `script_path` as of the latest release of a GitHub repository.
///
/// The Contents API is used instead of a raw URL so the script comes from a
/// tagged release rather than whatever the default branch holds.
async fn download_script(
    client: &reqwest::Client,
    repo: &str,
    script_path: &str,
) -> Result<Vec<u8>, BackendError> {
    let failed =
        |details: String| BackendError::install_failed("download installer script", details);

    let release: LatestRelease = github_json(
        client,
        &format!("https://api.github.com/repos/{repo}/releases/latest"),
    )
    .await
    .map_err(|error| failed(format!("could not find the latest {repo} release: {error}")))?;
    let tag = release.tag_name;

    let file: FileContent = github_json(
        client,
        &format!("https://api.github.com/repos/{repo}/contents/{script_path}?ref={tag}"),
    )
    .await
    .map_err(|error| failed(format!("could not fetch {script_path} at {tag}: {error}")))?;

    let script = file
        .content
        .and_then(|encoded| {
            // GitHub returns base64 with embedded newlines
            let cleaned: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
            base64::engine::general_purpose::STANDARD
                .decode(cleaned)
                .ok()
        })
        .ok_or_else(|| failed(format!("{repo} returned no content for {script_path}")))?;

    log::info!(
        "Downloaded {script_path} from {repo}@{tag} ({} bytes)",
        script.len()
    );
    Ok(script)
}

/// A running installer script and whatever it started, in a process group of their own.
/// Dropping it before the script has ended ends the group, so that a retry does not run beside
/// it: it blocks until every process in the group has ended or, after [`CLEANUP_GRACE`], been
/// sent SIGKILL. A process that moved to another group is left running.
struct Installer(Child);

impl Installer {
    fn start(script: &Path) -> std::io::Result<Self> {
        Command::new("bash")
            .arg(script)
            // Outside the terminal's foreground group, reading from it would hang.
            .stdin(Stdio::null())
            .process_group(0)
            .spawn()
            .map(Self)
    }
}

impl Drop for Installer {
    fn drop(&mut self) {
        // There is no id any more once the script has been waited for.
        let id = self.0.id().and_then(|id| i32::try_from(id).ok());
        let Some(group) = id.and_then(Pid::from_raw) else {
            return;
        };
        // Killed outright, git would leave lock files that make every retry fail.
        let _ = kill_process_group(group, Signal::TERM);
        let deadline = Instant::now() + CLEANUP_GRACE;
        while Instant::now() < deadline {
            // Until it is reaped, the script counts as a member of the group.
            let _ = self.0.try_wait();
            if test_kill_process_group(group).is_err() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = kill_process_group(group, Signal::KILL);
    }
}

async fn run_script(script: &Path) -> std::io::Result<ExitStatus> {
    Installer::start(script)?.0.wait().await
}

/// Download `script_path` from the latest release of the GitHub repository `repo`
/// (`owner/name`) and run it with bash. Dropping the future ends the script and what it
/// started.
///
/// # Errors
///
/// Returns [`BackendError::InstallFailed`] when downloading or executing the
/// script fails.
pub async fn run_github_install_script(
    client: &reqwest::Client,
    repo: &str,
    script_path: &str,
) -> Result<(), BackendError> {
    let script = download_script(client, repo, script_path).await?;

    let file = tempfile::Builder::new()
        .prefix("versi-install-")
        .suffix(".sh")
        .tempfile()
        .map_err(|error| BackendError::install_failed("create temp script", error.to_string()))?;
    tokio::fs::write(file.path(), &script)
        .await
        .map_err(|error| BackendError::install_failed("write temp script", error.to_string()))?;

    let status = run_script(file.path()).await?;
    if status.success() {
        Ok(())
    } else {
        Err(BackendError::install_failed(
            "run installer script",
            format!("{repo}/{script_path} failed"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

    use rustix::process::{Pid, test_kill_process};
    use tokio::time::{sleep, timeout};

    use super::run_script;

    /// Starts one child that cleans up when told to end, as git does, and one that ignores it.
    const SCRIPT: &str = r#"
cd "${0%/*}"
(trap 'rm lock' TERM; touch lock; sleep 30) &
(trap '' TERM; touch deaf; exec sleep 30) &
echo $! > pid
until [ -e lock ] && [ -e deaf ]; do sleep 0.01; done
touch started
wait
"#;

    #[tokio::test]
    async fn giving_up_on_an_installer_ends_what_it_started() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let script = dir.path().join("install.sh");
        fs::write(&script, SCRIPT).expect("write script");

        let limit = async {
            while !dir.path().join("started").exists() {
                sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::select! {
            result = run_script(&script) => panic!("the script ended by itself: {result:?}"),
            () = limit => {}
        }

        let pid = fs::read_to_string(dir.path().join("pid")).expect("read pid");
        let pid = Pid::from_raw(pid.trim().parse().expect("a number")).expect("a pid");
        // A killed process is gone only once init has reaped it.
        let gone = async {
            while test_kill_process(pid).is_ok() {
                sleep(Duration::from_millis(10)).await;
            }
        };
        timeout(Duration::from_secs(5), gone)
            .await
            .expect("a process started by the installer is still running");
        assert!(!dir.path().join("lock").exists(), "no time to clean up");
    }
}
