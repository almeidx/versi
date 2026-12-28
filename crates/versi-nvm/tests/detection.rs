use std::process::Command;

use versi_backend::{BackendProvider, ShellType};
use versi_nvm::NvmProvider;

/// The directory is read from the environment, so each case runs in a copy of this process.
#[test]
fn shells_are_set_up_for_the_directory_the_installer_uses() {
    if let Ok(expected) = std::env::var("EXPECTED_NVM_DIR") {
        let line = NvmProvider
            .default_manager()
            .shell_init_command(ShellType::Bash)
            .expect("nvm works in Bash");
        assert!(
            line.contains(&format!("NVM_DIR=\"{expected}\"")),
            "expected {expected} in: {line}"
        );
        return;
    }

    let xdg = ("XDG_CONFIG_HOME", "/home/user/.config");
    for (env, expected) in [
        (&[][..], "/home/user/.nvm"),
        (&[xdg], "/home/user/.config/nvm"),
        (&[xdg, ("NVM_DIR", "/opt/nvm")], "/opt/nvm"),
        // Relative directories mean nothing in a shell config.
        (
            &[("XDG_CONFIG_HOME", ".config"), ("NVM_DIR", "nvm")],
            "/home/user/.nvm",
        ),
    ] {
        let output = Command::new(std::env::current_exe().expect("path of this test"))
            .env_clear()
            .env("HOME", "/home/user")
            .envs(env.iter().copied())
            .env("EXPECTED_NVM_DIR", expected)
            .output()
            .expect("run this test again");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{env:?}: {stdout}");
    }
}
