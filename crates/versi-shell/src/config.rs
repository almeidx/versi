use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use versi_backend::ShellInitOptions;

pub struct ShellConfig {
    config_path: PathBuf,
    content: String,
}

impl ShellConfig {
    /// Load a shell config file; a missing file loads as empty.
    ///
    /// # Errors
    /// Returns an error if the config file exists but cannot be read.
    pub fn load(config_path: PathBuf) -> io::Result<Self> {
        let content = if config_path.exists() {
            fs::read_to_string(&config_path)?
        } else {
            String::new()
        };

        Ok(Self {
            config_path,
            content,
        })
    }

    pub(crate) fn has_init(&self, marker: &str) -> bool {
        self.content.contains(marker)
    }

    /// Read the init flags present on the lines containing `marker`.
    pub(crate) fn detect_options(&self, marker: &str) -> ShellInitOptions {
        let has_flag = |flag| {
            self.content
                .lines()
                .any(|line| line.contains(marker) && find_flag(line, flag).is_some())
        };

        ShellInitOptions {
            use_on_cd: has_flag("--use-on-cd"),
            resolve_engines: has_flag("--resolve-engines"),
            corepack_enabled: has_flag("--corepack-enabled"),
        }
    }

    /// Make the config initialize the backend with `options`.
    ///
    /// A config that already contains `marker` gets its flags updated;
    /// otherwise `init_command` is appended under a `# label` comment.
    /// Returns `Ok(false)` and leaves the file alone when there is neither an
    /// init line nor an `init_command` for this shell.
    ///
    /// # Errors
    /// Returns an error if the config file cannot be written.
    pub fn configure(
        &mut self,
        marker: &str,
        options: &ShellInitOptions,
        label: &str,
        init_command: Option<&str>,
    ) -> io::Result<bool> {
        if self.has_init(marker) {
            self.update_flags(marker, options)?;
        } else if let Some(init_command) = init_command {
            self.write(format!("{}\n# {label}\n{init_command}\n", self.content))?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// Make the flags on the lines containing `marker` match `options`,
    /// writing the file only if a line changed.
    ///
    /// # Errors
    /// Returns an error if the config file cannot be written.
    pub fn update_flags(&mut self, marker: &str, options: &ShellInitOptions) -> io::Result<()> {
        let modified = with_flags(&self.content, marker, options);
        if modified == self.content {
            Ok(())
        } else {
            self.write(modified)
        }
    }

    /// Replace the file through a temp file and rename, so a crash mid-write
    /// cannot truncate the user's shell config. A symlinked config (dotfile
    /// managers) stays a symlink, and the file keeps its permissions.
    fn write(&mut self, content: String) -> io::Result<()> {
        let target =
            fs::canonicalize(&self.config_path).unwrap_or_else(|_| self.config_path.clone());
        let parent = target.parent().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "config path has no parent directory",
            )
        })?;
        fs::create_dir_all(parent)?;

        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.write_all(content.as_bytes())?;
        if let Ok(metadata) = fs::metadata(&target) {
            fs::set_permissions(tmp.path(), metadata.permissions())?;
        }
        tmp.persist(&target)?;

        self.content = content;
        Ok(())
    }
}

/// `content` with the flags on every line containing `marker` set to match
/// `options`. Other lines and all line endings are kept as they are.
fn with_flags(content: &str, marker: &str, options: &ShellInitOptions) -> String {
    let mut result = String::with_capacity(content.len());
    for line_with_ending in content.split_inclusive('\n') {
        let line = line_with_ending.trim_end_matches(['\r', '\n']);
        if line.contains(marker) {
            let mut line = line.to_string();
            for (flag, enabled) in [
                ("--use-on-cd", options.use_on_cd),
                ("--resolve-engines", options.resolve_engines),
                ("--corepack-enabled", options.corepack_enabled),
            ] {
                set_flag(&mut line, marker, flag, enabled);
            }
            result.push_str(&line);
        } else {
            result.push_str(line);
        }
        result.push_str(&line_with_ending[line.len()..]);
    }
    result
}

/// Add `flag` right after `marker`, or remove it, so that its presence on
/// `line` matches `enabled`.
fn set_flag(line: &mut String, marker: &str, flag: &str, enabled: bool) {
    match (find_flag(line, flag), enabled) {
        (None, true) => {
            if let Some(start) = line.find(marker) {
                line.insert_str(start + marker.len(), &format!(" {flag}"));
            }
        }
        (Some(start), false) => {
            let bytes = line.as_bytes();
            let end = start + flag.len();
            // Take one adjacent space along to avoid leaving a double space.
            let range = if start > 0 && bytes[start - 1] == b' ' {
                start - 1..end
            } else if bytes.get(end) == Some(&b' ') {
                start..end + 1
            } else {
                start..end
            };
            line.replace_range(range, "");
        }
        _ => {}
    }
}

/// Byte offset of `flag` on `line` as a whole token: `--use-on-cd` is not
/// found inside `--use-on-cd-auto`.
fn find_flag(line: &str, flag: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let is_flag_char = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'-';

    line.match_indices(flag)
        .map(|(start, _)| start)
        .find(|&start| {
            let before = start.checked_sub(1).map(|index| &bytes[index]);
            let after = bytes.get(start + flag.len());
            !before.is_some_and(is_flag_char) && !after.is_some_and(is_flag_char)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(use_on_cd: bool, resolve_engines: bool) -> ShellInitOptions {
        ShellInitOptions {
            use_on_cd,
            resolve_engines,
            corepack_enabled: false,
        }
    }

    #[test]
    fn detect_options_reads_only_lines_with_marker() {
        let config = ShellConfig {
            config_path: PathBuf::from("/test/.bashrc"),
            content: "eval \"$(fnm env --use-on-cd --shell bash)\"\n\
                      eval \"$(other env --resolve-engines --corepack-enabled)\"\n"
                .to_string(),
        };

        let options = config.detect_options("fnm env");

        assert!(options.use_on_cd);
        assert!(!options.resolve_engines);
        assert!(!options.corepack_enabled);
    }

    #[test]
    fn with_flags_adds_flag_after_marker() {
        assert_eq!(
            with_flags(
                r#"eval "$(fnm env --use-on-cd --shell bash)""#,
                "fnm env",
                &options(true, true)
            ),
            r#"eval "$(fnm env --resolve-engines --use-on-cd --shell bash)""#
        );
    }

    #[test]
    fn with_flags_matches_whole_flag_tokens() {
        let longer_only = r#"eval "$(fnm env --use-on-cd-auto --shell bash)""#;
        assert_eq!(
            with_flags(longer_only, "fnm env", &options(false, false)),
            longer_only
        );
        assert_eq!(
            with_flags(
                r#"eval "$(fnm env --use-on-cd-auto --use-on-cd --shell bash)""#,
                "fnm env",
                &options(false, false)
            ),
            longer_only
        );
    }

    #[test]
    fn with_flags_ignores_flags_on_lines_without_marker() {
        assert_eq!(
            with_flags(
                "other-tool --use-on-cd\neval \"$(fnm env --resolve-engines)\"\n",
                "fnm env",
                &options(true, false)
            ),
            "other-tool --use-on-cd\neval \"$(fnm env --use-on-cd)\"\n"
        );
    }

    #[test]
    fn with_flags_preserves_line_endings() {
        assert_eq!(
            with_flags(
                "# profile\r\nfnm env --use-on-cd | Out-String | Invoke-Expression\r\n\r\nunix line\nlast",
                "fnm env",
                &options(false, true)
            ),
            "# profile\r\nfnm env --resolve-engines | Out-String | Invoke-Expression\r\n\r\nunix line\nlast"
        );
    }
}
