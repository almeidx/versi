use std::fs;
use std::path::Path;
use std::process::Command;

use versi_fnm::FnmBackend;

/// Creates an fnm in each of `dirs` below a home directory and checks that the first is the one
/// found. As detection reads the environment, it runs in a copy of this process.
fn assert_first_is_found(test: &str, dirs: &[&str], env: &[(&str, &str)]) {
    let home = tempfile::tempdir().expect("create home");
    for dir in dirs {
        let dir = home.path().join(dir);
        fs::create_dir_all(&dir).expect("create fnm directory");
        fs::write(dir.join("fnm"), "").expect("write fnm");
    }

    let output = Command::new(std::env::current_exe().expect("path of this test"))
        .args(["--exact", test])
        .env_clear()
        .env("HOME", home.path())
        .envs(env.iter().map(|(name, dir)| (name, home.path().join(dir))))
        .env("EXPECTED_FNM", home.path().join(dirs[0]).join("fnm"))
        .output()
        .expect("run detection");
    let stdout = String::from_utf8_lossy(&output.stdout);
    // A name that matches no test succeeds too.
    let passed = output.status.success() && stdout.contains("1 passed");
    assert!(passed, "{dirs:?}: {stdout}");
}

/// In the copy of this process, checks what is found; returns whether this is the copy.
fn is_detecting() -> bool {
    let expected = std::env::var_os("EXPECTED_FNM");
    if let Some(expected) = &expected {
        let found = FnmBackend::detect().map(|backend| backend.path);
        assert_eq!(found.as_deref(), Some(Path::new(expected)));
    }
    expected.is_some()
}

#[test]
fn fnm_is_found_where_its_installer_puts_it() {
    // One installed for the whole system is found first.
    let system = [
        "/opt/homebrew/bin/fnm",
        "/usr/local/bin/fnm",
        "/usr/bin/fnm",
    ];
    if is_detecting() || system.iter().any(|path| Path::new(path).exists()) {
        return;
    }
    let test = "fnm_is_found_where_its_installer_puts_it";
    assert_first_is_found(test, &[".local/share/fnm"], &[]);
    assert_first_is_found(test, &["data/fnm"], &[("XDG_DATA_HOME", "data")]);
}

#[test]
fn a_leftover_of_the_installer_does_not_replace_the_fnm_in_use() {
    if is_detecting() {
        return;
    }
    for in_use in [".fnm", ".local/bin", ".cargo/bin"] {
        assert_first_is_found(
            "a_leftover_of_the_installer_does_not_replace_the_fnm_in_use",
            &[in_use, ".local/share/fnm", "data/fnm"],
            &[("XDG_DATA_HOME", "data")],
        );
    }
}
