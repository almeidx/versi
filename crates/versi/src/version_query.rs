//! Search over the remote version list.

use std::collections::HashMap;

use versi_backend::RemoteVersion;

const RESULT_LIMIT: usize = 50;

/// Versions matching `query`, newest first, one per minor line.
///
/// A query is a version prefix (`22`, `v22.1`, `27.0.0-alpha`), an LTS codename (`jod`,
/// `lts/jod`), `lts` for the newest release of every LTS line, or `latest` for the newest
/// release overall, which an alpha release is not.
pub fn search<'a>(versions: &'a [RemoteVersion], query: &str) -> Vec<&'a RemoteVersion> {
    let query = query.trim().to_lowercase();

    let matches: Vec<&RemoteVersion> = match query.as_str() {
        "" => Vec::new(),
        "latest" | "current" | "stable" => versions
            .iter()
            .filter(|version| !version.version.is_alpha())
            .max_by_key(|version| version.version)
            .into_iter()
            .collect(),
        "lts" | "lts/*" => newest_per(
            versions
                .iter()
                .filter(|version| version.lts_codename.is_some()),
            |version| (version.version.major, 0),
        ),
        _ => {
            let codename = query.strip_prefix("lts/").unwrap_or(&query);
            let number = query.strip_prefix('v').unwrap_or(&query);
            if number.starts_with(|c: char| c.is_ascii_digit()) {
                let prefix = format!("v{number}");
                newest_per(
                    versions
                        .iter()
                        .filter(|version| version.version.to_string().starts_with(&prefix)),
                    |version| (version.version.major, version.version.minor),
                )
            } else {
                newest_per(
                    versions.iter().filter(|version| {
                        version
                            .lts_codename
                            .as_ref()
                            .is_some_and(|name| name.to_lowercase().contains(codename))
                    }),
                    |version| (version.version.major, version.version.minor),
                )
            }
        }
    };

    matches.into_iter().take(RESULT_LIMIT).collect()
}

fn newest_per<'a>(
    versions: impl Iterator<Item = &'a RemoteVersion>,
    line: impl Fn(&RemoteVersion) -> (u32, u32),
) -> Vec<&'a RemoteVersion> {
    let mut newest: HashMap<(u32, u32), &RemoteVersion> = HashMap::new();
    for version in versions {
        newest
            .entry(line(version))
            .and_modify(|current| {
                if version.version > current.version {
                    *current = version;
                }
            })
            .or_insert(version);
    }
    let mut newest: Vec<&RemoteVersion> = newest.into_values().collect();
    newest.sort_by_key(|version| std::cmp::Reverse(version.version));
    newest
}

#[cfg(test)]
mod tests {
    use super::search;
    use crate::test_fixtures::remote;

    fn found(versions: &[versi_backend::RemoteVersion], query: &str) -> Vec<String> {
        search(versions, query)
            .into_iter()
            .map(|version| version.version.to_string())
            .collect()
    }

    fn sample() -> Vec<versi_backend::RemoteVersion> {
        vec![
            remote("v27.0.0-alpha.0.6.0", None),
            remote("v27.0.0-alpha.0.5.0", None),
            remote("v24.22.3", Some("Krypton")),
            remote("v24.1.0", None),
            remote("v22.12.0", Some("Jod")),
            remote("v22.11.1", Some("Jod")),
            remote("v22.11.0", Some("Jod")),
            remote("v22.1.0", None),
            remote("v20.18.0", Some("Iron")),
        ]
    }

    #[test]
    fn number_matches_version_prefix_and_keeps_newest_patch_per_minor() {
        assert_eq!(
            found(&sample(), "22"),
            vec!["v22.12.0", "v22.11.1", "v22.1.0"]
        );
        assert_eq!(found(&sample(), "v22.11"), vec!["v22.11.1"]);
    }

    #[test]
    fn a_release_line_in_alpha_is_found_by_its_number() {
        assert_eq!(found(&sample(), "27"), vec!["v27.0.0-alpha.0.6.0"]);
        assert_eq!(
            found(&sample(), "27.0.0-alpha.0.5"),
            vec!["v27.0.0-alpha.0.5.0"]
        );
    }

    #[test]
    fn aliases_resolve_to_newest_releases() {
        assert_eq!(found(&sample(), "latest"), vec!["v24.22.3"]);
        assert_eq!(
            found(&sample(), "LTS"),
            vec!["v24.22.3", "v22.12.0", "v20.18.0"]
        );
    }

    #[test]
    fn codename_matches_with_or_without_lts_prefix() {
        assert_eq!(found(&sample(), "iron"), vec!["v20.18.0"]);
        assert_eq!(found(&sample(), "lts/jod"), vec!["v22.12.0", "v22.11.1"]);
    }
}
