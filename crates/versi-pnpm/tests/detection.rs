use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use versi_backend::{BackendProvider, ShellType};
use versi_pnpm::PnpmProvider;

/// Runs `test` in a copy of this process, as what it checks is read from the environment.
fn run_with_env(test: &str, home: &Path, env: &[(&str, &Path)]) -> Output {
    Command::new(std::env::current_exe().expect("path of this test"))
        .args(["--exact", test])
        .env_clear()
        .env("RUN_WITH_ENV", "1")
        .env("HOME", home)
        .envs(env.iter().copied())
        .output()
        .expect("run this test again")
}

fn is_run_with_env() -> bool {
    std::env::var_os("RUN_WITH_ENV").is_some()
}

fn assert_passed(output: &Output) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    // A name that matches no test succeeds too.
    let passed = output.status.success() && stdout.contains("1 passed");
    assert!(passed, "{stdout}");
}

#[tokio::test]
async fn an_old_pnpm_on_path_does_not_hide_the_installed_one() {
    if is_run_with_env() {
        let detected = PnpmProvider.detect().await;
        let version = detected.and_then(|backend| backend.version);
        assert_eq!(version.as_deref(), Some("12.1.0"));
        return;
    }

    let home = tempfile::tempdir().expect("create home");
    let on_path = home.path().join("old");
    let data = home.path().join("data");
    for (dir, version) in [(&on_path, "9.15.0"), (&data.join("pnpm/bin"), "12.1.0")] {
        fs::create_dir_all(dir).expect("create pnpm directory");
        let pnpm = dir.join("pnpm");
        fs::write(&pnpm, format!("#!/bin/sh\necho {version}\n")).expect("write mock pnpm");
        fs::set_permissions(&pnpm, fs::Permissions::from_mode(0o755)).expect("make executable");
    }

    assert_passed(&run_with_env(
        "an_old_pnpm_on_path_does_not_hide_the_installed_one",
        home.path(),
        &[("PATH", &on_path), ("XDG_DATA_HOME", &data)],
    ));
}

#[test]
fn a_relative_home_is_not_written_to_a_shell_config() {
    if is_run_with_env() {
        let line = PnpmProvider
            .default_manager()
            .shell_init_command(ShellType::Bash)
            .expect("pnpm works in Bash");
        assert!(line.contains("PNPM_HOME=\"/home/user/"), "{line}");
        return;
    }

    for name in ["PNPM_HOME", "XDG_DATA_HOME"] {
        assert_passed(&run_with_env(
            "a_relative_home_is_not_written_to_a_shell_config",
            Path::new("/home/user"),
            &[(name, Path::new("relative"))],
        ));
    }
}
