use log::debug;
use versi_backend::{InstalledVersion, NodeVersion, RemoteVersion};

pub(crate) fn parse_installed_versions(output: &str) -> Vec<InstalledVersion> {
    let mut default_version: Option<NodeVersion> = None;

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("default")
            && let Some((_, after_arrow)) = trimmed.split_once("-> ")
        {
            let resolved = after_arrow
                .rsplit_once("(-> ")
                .map_or(after_arrow, |(_, inner)| inner.trim_end_matches(')'));
            let version_str = resolved
                .trim()
                .trim_start_matches('v')
                .split(|c: char| !c.is_ascii_digit() && c != '.')
                .next()
                .unwrap_or("");
            if let Ok(v) = version_str.parse() {
                default_version = Some(v);
            }
        }
    }

    let mut versions = Vec::new();

    for line in output.lines() {
        let trimmed = line.trim();
        if ["default", "node", "stable", "iojs", "lts/", "system"]
            .iter()
            .any(|alias| trimmed.starts_with(alias))
        {
            continue;
        }

        let version_str = trimmed
            .trim_start_matches("->")
            .trim_start()
            .trim_start_matches('v')
            .split_whitespace()
            .next()
            .unwrap_or("");
        if version_str.is_empty() {
            continue;
        }

        match version_str.parse::<NodeVersion>() {
            Ok(version) => versions.push(InstalledVersion {
                version,
                is_default: default_version == Some(version),
            }),
            Err(e) => debug!("Skipping unparseable installed version {version_str:?}: {e}"),
        }
    }

    versions
}

pub(crate) fn parse_remote_versions(output: &str) -> Vec<RemoteVersion> {
    let mut versions = Vec::new();

    for line in output.lines() {
        let version_part = line.trim().trim_start_matches('v');
        let (version_str, rest) = version_part
            .split_once(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or((version_part, ""));
        if version_str.is_empty() {
            continue;
        }

        match version_str.parse::<NodeVersion>() {
            Ok(version) => versions.push(RemoteVersion {
                version,
                lts_codename: rest
                    .split_once("LTS: ")
                    .and_then(|(_, after)| after.split(')').next())
                    .map(str::to_string),
                is_latest: rest.contains("Latest LTS"),
            }),
            Err(e) => debug!("Skipping unparseable remote version {version_str:?}: {e}"),
        }
    }

    versions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_installed_versions_marks_default_and_skips_aliases() {
        let output = "->     v20.11.0\n       v18.19.1\ndefault -> 20 (-> v20.11.0)\nnode -> stable (-> v20.11.0) (default)\nstable -> 20.11 (-> v20.11.0)\nlts/* -> lts/iron (-> v20.11.0)\nlts/iron -> v20.11.0\n";
        let versions: Vec<_> = parse_installed_versions(output)
            .into_iter()
            .map(|v| (v.version.to_string(), v.is_default))
            .collect();

        assert_eq!(
            versions,
            [
                ("v20.11.0".to_string(), true),
                ("v18.19.1".to_string(), false)
            ]
        );
    }

    #[test]
    fn parse_remote_versions_reads_lts_annotations() {
        let output = "        v18.19.0   (LTS: Hydrogen)\n        v20.11.0   (Latest LTS: Iron)\n        v21.0.0\n";
        let versions: Vec<_> = parse_remote_versions(output)
            .into_iter()
            .map(|v| (v.version.to_string(), v.lts_codename, v.is_latest))
            .collect();

        assert_eq!(
            versions,
            [
                ("v18.19.0".to_string(), Some("Hydrogen".to_string()), false),
                ("v20.11.0".to_string(), Some("Iron".to_string()), true),
                ("v21.0.0".to_string(), None, false),
            ]
        );
    }
}
