#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShellType {
    Bash,
    Zsh,
    Fish,
}

impl ShellType {
    pub const ALL: [Self; 3] = [Self::Bash, Self::Zsh, Self::Fish];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            ShellType::Bash => "Bash",
            ShellType::Zsh => "Zsh",
            ShellType::Fish => "Fish",
        }
    }

    #[must_use]
    pub fn binary(self) -> &'static str {
        match self {
            ShellType::Bash => "bash",
            ShellType::Zsh => "zsh",
            ShellType::Fish => "fish",
        }
    }
}

/// An optional flag of a backend's shell init line that the user can turn on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellFlag {
    /// How settings refer to the flag.
    pub key: &'static str,
    /// The flag as written in the init line, e.g. `--use-on-cd`.
    pub flag: &'static str,
    /// What the flag does, for the settings page.
    pub label: &'static str,
    pub default: bool,
}
