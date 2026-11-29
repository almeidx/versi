use super::Operation;

/// A quick action in progress: a fixed set of queued operations tracked as one unit.
#[derive(Debug, Clone)]
pub struct Batch {
    /// Shown in the status bar, e.g. "Updating".
    pub label: &'static str,
    /// Operations that have not finished yet.
    pub remaining: Vec<Operation>,
    pub total: usize,
}

impl Batch {
    pub fn new(label: &'static str, steps: Vec<Operation>) -> Self {
        Self {
            label,
            total: steps.len(),
            remaining: steps,
        }
    }

    pub fn done(&self) -> usize {
        self.total - self.remaining.len()
    }

    /// Marks `operation` finished. Returns whether it belonged to this batch.
    pub fn finish(&mut self, operation: &Operation) -> bool {
        let before = self.remaining.len();
        self.remaining.retain(|step| step != operation);
        self.remaining.len() != before
    }
}
