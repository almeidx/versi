use tempfile::tempdir;
use versi_shell::ShellConfig;

const MARKER: &str = "fnm env";

fn options(use_on_cd: bool, resolve_engines: bool) -> [(&'static str, bool); 3] {
    [
        ("--use-on-cd", use_on_cd),
        ("--resolve-engines", resolve_engines),
        ("--corepack-enabled", false),
    ]
}

#[test]
fn configure_appends_init_with_its_flags_then_updates_them() {
    let temp_dir = tempdir().expect("create temp dir");
    let config_path = temp_dir.path().join(".bashrc");
    std::fs::write(&config_path, "export PATH=$PATH:/usr/local/bin\n").expect("write config");
    let init = r#"eval "$(fnm env --shell bash)""#;

    let mut config = ShellConfig::load(config_path.clone()).expect("load config");
    let configured = config
        .configure(MARKER, &options(true, false), "fnm", Some(init))
        .expect("append init");
    assert!(configured);
    assert_eq!(
        std::fs::read_to_string(&config_path).expect("read config"),
        "export PATH=$PATH:/usr/local/bin\n\n# fnm\neval \"$(fnm env --use-on-cd --shell bash)\"\n"
    );

    let mut config = ShellConfig::load(config_path.clone()).expect("reload config");
    let configured = config
        .configure(MARKER, &options(true, true), "fnm", Some(init))
        .expect("update flags");
    assert!(configured);
    assert_eq!(
        std::fs::read_to_string(&config_path).expect("read config"),
        "export PATH=$PATH:/usr/local/bin\n\n# fnm\n\
         eval \"$(fnm env --resolve-engines --use-on-cd --shell bash)\"\n"
    );
}

#[test]
fn configure_creates_missing_config_once() {
    let temp_dir = tempdir().expect("create temp dir");
    let config_path = temp_dir.path().join("nested/.config/fish/config.fish");
    let init = "fnm env --shell fish | source";

    let mut config = ShellConfig::load(config_path.clone()).expect("load config");
    let configured = config
        .configure(MARKER, &options(false, false), "fnm", None)
        .expect("configure without init command");
    assert!(!configured);
    assert!(!config_path.exists());

    for _ in 0..2 {
        let mut config = ShellConfig::load(config_path.clone()).expect("load config");
        config
            .configure(MARKER, &options(false, false), "fnm", Some(init))
            .expect("configure");
    }

    assert_eq!(
        std::fs::read_to_string(&config_path).expect("read config"),
        "\n# fnm\nfnm env --shell fish | source\n"
    );
}

#[test]
fn update_flags_removes_disabled_flags_without_touching_other_content() {
    let temp_dir = tempdir().expect("create temp dir");
    let config_path = temp_dir.path().join(".zshrc");
    std::fs::write(
        &config_path,
        "# keep me\n\
         eval \"$(fnm env --use-on-cd --resolve-engines --corepack-enabled --shell zsh)\"\n",
    )
    .expect("write config");

    let mut config = ShellConfig::load(config_path.clone()).expect("load config");
    config
        .update_flags(MARKER, &options(false, true))
        .expect("update flags");

    assert_eq!(
        std::fs::read_to_string(&config_path).expect("read config"),
        "# keep me\neval \"$(fnm env --resolve-engines --shell zsh)\"\n"
    );
}

#[test]
fn update_flags_without_changes_does_not_rewrite_the_file() {
    let temp_dir = tempdir().expect("create temp dir");
    let config_path = temp_dir.path().join(".zshrc");
    let original = "export PATH=$PATH:/usr/local/bin\n\
                    eval \"$(fnm env --use-on-cd --resolve-engines --shell zsh)\"\n";
    std::fs::write(&config_path, original).expect("write config");
    let modified = |path| {
        std::fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .expect("read mtime")
    };
    let written_at = modified(&config_path);

    let mut config = ShellConfig::load(config_path.clone()).expect("load config");
    config
        .update_flags(MARKER, &options(true, true))
        .expect("update flags");

    assert_eq!(
        std::fs::read_to_string(&config_path).expect("read config"),
        original
    );
    assert_eq!(modified(&config_path), written_at);
}

#[test]
fn configure_keeps_a_symlinked_config_and_its_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = tempdir().expect("create temp dir");
    let dotfiles = temp_dir.path().join("dotfiles/bashrc");
    std::fs::create_dir_all(dotfiles.parent().expect("parent")).expect("create dotfiles dir");
    std::fs::write(&dotfiles, "# mine\n").expect("write config");
    std::fs::set_permissions(&dotfiles, std::fs::Permissions::from_mode(0o644))
        .expect("set permissions");
    let link = temp_dir.path().join(".bashrc");
    std::os::unix::fs::symlink(&dotfiles, &link).expect("create symlink");

    let mut config = ShellConfig::load(link.clone()).expect("load config");
    config
        .configure(
            MARKER,
            &options(false, false),
            "fnm",
            Some("eval \"$(fnm env)\""),
        )
        .expect("configure");

    assert!(
        std::fs::symlink_metadata(&link)
            .expect("link metadata")
            .file_type()
            .is_symlink()
    );
    let written = std::fs::read_to_string(&dotfiles).expect("read target");
    assert!(written.starts_with("# mine\n") && written.contains("fnm env"));
    let mode = std::fs::metadata(&dotfiles)
        .expect("target metadata")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o644);
}
