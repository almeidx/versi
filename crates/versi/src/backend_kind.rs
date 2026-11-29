use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendKind {
    Fnm,
    Nvm,
    Pnpm,
}

impl BackendKind {
    pub const DEFAULT: Self = Self::Fnm;

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fnm => "fnm",
            Self::Nvm => "nvm",
            Self::Pnpm => "pnpm",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "fnm" => Some(Self::Fnm),
            "nvm" => Some(Self::Nvm),
            "pnpm" => Some(Self::Pnpm),
            _ => None,
        }
    }
}

impl std::fmt::Display for BackendKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use versi_backend::BackendProvider;

    use super::BackendKind;

    #[test]
    fn provider_names_map_to_their_backend_kind() {
        assert_eq!(
            BackendKind::from_name(versi_fnm::FnmProvider.name()),
            Some(BackendKind::Fnm)
        );
        assert_eq!(
            BackendKind::from_name(versi_nvm::NvmProvider.name()),
            Some(BackendKind::Nvm)
        );
        assert_eq!(
            BackendKind::from_name(versi_pnpm::PnpmProvider.name()),
            Some(BackendKind::Pnpm)
        );
    }
}
