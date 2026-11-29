use std::collections::VecDeque;

use versi_backend::NodeVersion;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Install { version: NodeVersion },
    Uninstall { version: NodeVersion },
    SetDefault { version: NodeVersion },
}

impl Operation {
    pub fn version(&self) -> NodeVersion {
        match self {
            Self::Install { version }
            | Self::Uninstall { version }
            | Self::SetDefault { version } => *version,
        }
    }
}

/// Installs run concurrently; uninstall and set-default are exclusive and run one at a time
/// while no install is active. Pending operations start in the order they were queued.
#[derive(Debug, Default)]
pub struct OperationQueue {
    pub active_installs: Vec<Operation>,
    pub exclusive_op: Option<Operation>,
    pub pending: VecDeque<Operation>,
}

impl OperationQueue {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `operation` is queued or running.
    pub fn contains(&self, operation: &Operation) -> bool {
        self.pending.contains(operation)
            || self.active_installs.contains(operation)
            || self.exclusive_op.as_ref() == Some(operation)
    }

    pub fn has_pending_for_version(&self, version: NodeVersion) -> bool {
        self.pending.iter().any(|op| op.version() == version)
    }

    pub fn active_operation_for(&self, version: NodeVersion) -> Option<&Operation> {
        self.active_installs
            .iter()
            .chain(&self.exclusive_op)
            .find(|op| op.version() == version)
    }

    pub fn has_active_install(&self, version: NodeVersion) -> bool {
        self.active_installs
            .contains(&Operation::Install { version })
    }

    pub fn enqueue(&mut self, op: Operation) {
        self.pending.push_back(op);
    }

    /// Removes and returns the pending operations matching `predicate`.
    pub fn remove_pending_matching(
        &mut self,
        predicate: impl Fn(&Operation) -> bool,
    ) -> Vec<Operation> {
        let (removed, kept): (Vec<_>, Vec<_>) =
            self.pending.drain(..).partition(|op| predicate(op));
        self.pending = kept.into();
        removed
    }

    pub fn start_install(&mut self, version: NodeVersion) {
        self.active_installs.push(Operation::Install { version });
    }

    pub fn start_exclusive(&mut self, op: Operation) {
        self.exclusive_op = Some(op);
    }

    pub fn complete_exclusive(&mut self) {
        self.exclusive_op = None;
    }

    pub fn remove_completed_install(&mut self, version: NodeVersion) {
        self.active_installs.retain(|op| op.version() != version);
    }

    /// Takes what may start now: every install at the front of the queue, or, when no install
    /// is running or about to start, the exclusive operation at the front.
    pub fn drain_next(&mut self) -> (Vec<NodeVersion>, Option<Operation>) {
        let mut installs = Vec::new();
        if self.exclusive_op.is_some() {
            return (installs, None);
        }

        while let Some(Operation::Install { version }) = self.pending.front().copied() {
            self.pending.pop_front();
            installs.push(version);
        }

        let exclusive = if installs.is_empty() && self.active_installs.is_empty() {
            self.pending.pop_front()
        } else {
            None
        };
        (installs, exclusive)
    }
}

#[cfg(test)]
mod tests {
    use super::{Operation, OperationQueue};
    use versi_backend::NodeVersion;

    fn install(major: u32) -> Operation {
        Operation::Install {
            version: NodeVersion::new(major, 0, 0),
        }
    }

    fn uninstall(major: u32) -> Operation {
        Operation::Uninstall {
            version: NodeVersion::new(major, 0, 0),
        }
    }

    #[test]
    fn drain_starts_leading_installs_and_holds_back_the_exclusive_behind_them() {
        let mut queue = OperationQueue::new();
        for op in [install(22), install(20), uninstall(18), install(16)] {
            queue.enqueue(op);
        }

        let (installs, exclusive) = queue.drain_next();

        assert_eq!(
            installs,
            vec![NodeVersion::new(22, 0, 0), NodeVersion::new(20, 0, 0)]
        );
        assert_eq!(exclusive, None);
        assert_eq!(queue.pending, [uninstall(18), install(16)]);
    }

    #[test]
    fn drain_waits_for_active_installs_before_an_exclusive_operation() {
        let mut queue = OperationQueue::new();
        queue.start_install(NodeVersion::new(22, 0, 0));
        queue.enqueue(uninstall(18));

        assert_eq!(queue.drain_next(), (vec![], None));

        queue.remove_completed_install(NodeVersion::new(22, 0, 0));
        assert_eq!(queue.drain_next(), (vec![], Some(uninstall(18))));
    }

    #[test]
    fn drain_starts_nothing_while_an_exclusive_operation_runs() {
        let mut queue = OperationQueue::new();
        queue.start_exclusive(uninstall(18));
        queue.enqueue(install(22));

        assert_eq!(queue.drain_next(), (vec![], None));
    }

    #[test]
    fn remove_pending_matching_keeps_the_order_of_the_rest() {
        let mut queue = OperationQueue::new();
        for op in [install(22), uninstall(18), install(16)] {
            queue.enqueue(op);
        }

        let removed = queue.remove_pending_matching(|op| matches!(op, Operation::Install { .. }));

        assert_eq!(removed, vec![install(22), install(16)]);
        assert_eq!(queue.pending, [uninstall(18)]);
    }
}
