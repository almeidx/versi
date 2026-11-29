use versi_backend::{InstalledVersion, RemoteVersion};

/// Parse `fnm list` output, e.g. `* v20.11.0 default`. Lines without a
/// version (such as `* system`) are skipped.
pub(crate) fn parse_installed_versions(output: &str) -> Vec<InstalledVersion> {
    output
        .lines()
        .filter_map(|line| {
            let version_str = line.split_whitespace().find(|s| s.starts_with('v'))?;

            Some(InstalledVersion {
                version: version_str.parse().ok()?,
                is_default: line.contains("default"),
            })
        })
        .collect()
}

/// Parse `fnm list-remote` output, e.g. `v20.18.0 (Iron)`.
pub(crate) fn parse_remote_versions(output: &str) -> Vec<RemoteVersion> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            let (version_part, rest) = line.split_once(' ').unwrap_or((line, ""));

            Some(RemoteVersion {
                version: version_part.parse().ok()?,
                lts_codename: rest
                    .trim()
                    .strip_prefix('(')
                    .and_then(|s| s.strip_suffix(')'))
                    .map(str::to_string),
                is_latest: false,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_installed_versions_marks_default_and_skips_system() {
        let output = "* v20.11.0 default\n  v18.19.1  \n* v16.20.2\nsystem\n* system\n";
        let versions: Vec<_> = parse_installed_versions(output)
            .into_iter()
            .map(|v| (v.version.to_string(), v.is_default))
            .collect();

        assert_eq!(
            versions,
            [
                ("v20.11.0".to_string(), true),
                ("v18.19.1".to_string(), false),
                ("v16.20.2".to_string(), false),
            ]
        );
    }

    #[test]
    fn parse_remote_versions_reads_lts_codename() {
        let output = "v22.0.0\nv21.7.3\nv20.18.0 (Iron)\n";
        let versions: Vec<_> = parse_remote_versions(output)
            .into_iter()
            .map(|v| (v.version.to_string(), v.lts_codename))
            .collect();

        assert_eq!(
            versions,
            [
                ("v22.0.0".to_string(), None),
                ("v21.7.3".to_string(), None),
                ("v20.18.0".to_string(), Some("Iron".to_string())),
            ]
        );
    }
}
