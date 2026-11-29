use versi_backend::BackendProvider;

/// The version managers Versi can drive. Everything that enumerates backends goes through
/// [`BackendKind::ALL`], and everything backend-specific through [`BackendKind::provider`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BackendKind {
    Fnm,
    Nvm,
    Pnpm,
}

impl BackendKind {
    pub const ALL: [Self; 3] = [Self::Fnm, Self::Nvm, Self::Pnpm];
    pub const DEFAULT: Self = Self::Fnm;

    pub fn provider(self) -> &'static dyn BackendProvider {
        match self {
            Self::Fnm => &versi_fnm::FnmProvider,
            Self::Nvm => &versi_nvm::NvmProvider,
            Self::Pnpm => &versi_pnpm::PnpmProvider,
        }
    }

    pub fn as_str(self) -> &'static str {
        self.provider().name()
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == name)
    }
}

impl std::fmt::Display for BackendKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl serde::Serialize for BackendKind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}
