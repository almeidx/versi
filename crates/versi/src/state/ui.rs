use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuTarget {
    Version(versi_backend::NodeVersion),
    /// All installed versions of one major.
    Major(u32),
}

#[derive(Debug, Clone, Copy)]
pub struct ContextMenu {
    pub target: MenuTarget,
    pub position: iced::Point,
}

/// A failed operation, reported in the strip above the status bar.
#[derive(Debug, Clone)]
pub struct Notice {
    pub id: usize,
    pub message: String,
    created_at: Instant,
}

impl Notice {
    pub fn new(id: usize, message: String) -> Self {
        Self {
            id,
            message,
            created_at: Instant::now(),
        }
    }

    pub fn is_older_than(&self, age: Duration) -> bool {
        self.created_at.elapsed() >= age
    }
}
