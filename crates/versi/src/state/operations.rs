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
    active_installs: Vec<Operation>,
    exclusive_op: Option<Operation>,
    pending: VecDeque<Operation>,
}

impl OperationQueue {
    /// Whether `operation` is queued or running.
    pub fn contains(&self, operation: &Operation) -> bool {
        self.pending.contains(operation) || self.running().any(|running| running == operation)
    }

    pub fn has_pending_for_version(&self, version: NodeVersion) -> bool {
        self.pending.iter().any(|op| op.version() == version)
    }

    pub fn running(&self) -> impl Iterator<Item = &Operation> {
        self.active_installs.iter().chain(&self.exclusive_op)
    }

    pub fn active_operation_for(&self, version: NodeVersion) -> Option<&Operation> {
        self.running().find(|op| op.version() == version)
    }

    pub fn has_active_install(&self, version: NodeVersion) -> bool {
        self.active_installs
            .contains(&Operation::Install { version })
    }

    /// How many operations are queued or running.
    pub fn len(&self) -> usize {
        self.pending.len() + self.running().count()
    }

    pub fn enqueue(&mut self, op: Operation) {
        self.pending.push_back(op);
    }

    pub fn remove_pending_matching(
        &mut self,
        predicate: impl Fn(&Operation) -> bool,
    ) -> Vec<Operation> {
        let (removed, kept): (Vec<_>, Vec<_>) =
            self.pending.drain(..).partition(|op| predicate(op));
        self.pending = kept.into();
        removed
    }

    /// Makes active, and returns, what may start now: every install at the front of the
    /// queue, or, when no install is running, the exclusive operation at the front.
    pub fn start_next(&mut self) -> Vec<Operation> {
        if self.exclusive_op.is_some() {
            return Vec::new();
        }

        let mut started = Vec::new();
        while let Some(install @ Operation::Install { .. }) = self.pending.front().copied() {
            self.pending.pop_front();
            started.push(install);
        }
        self.active_installs.extend(&started);

        if self.active_installs.is_empty() {
            self.exclusive_op = self.pending.pop_front();
            started.extend(self.exclusive_op);
        }
        started
    }

    pub fn complete(&mut self, operation: &Operation) {
        self.active_installs.retain(|active| active != operation);
        if self.exclusive_op.as_ref() == Some(operation) {
            self.exclusive_op = None;
        }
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

    fn queue(operations: &[Operation]) -> OperationQueue {
        let mut queue = OperationQueue::default();
        for operation in operations {
            queue.enqueue(*operation);
        }
        queue
    }

    #[test]
    fn leading_installs_start_together_and_the_exclusive_behind_them_waits_for_all_of_them() {
        let mut queue = queue(&[install(22), install(20), uninstall(18), install(16)]);

        assert_eq!(queue.start_next(), [install(22), install(20)]);
        assert_eq!(queue.len(), 4);

        queue.complete(&install(22));
        assert_eq!(queue.start_next(), []);

        queue.complete(&install(20));
        assert_eq!(queue.start_next(), [uninstall(18)]);
        assert!(queue.contains(&install(16)));
    }

    #[test]
    fn nothing_starts_while_an_exclusive_operation_runs() {
        let mut queue = queue(&[uninstall(18), install(22)]);

        assert_eq!(queue.start_next(), [uninstall(18)]);
        assert_eq!(queue.start_next(), []);

        queue.complete(&uninstall(18));
        assert_eq!(queue.start_next(), [install(22)]);
    }

    #[test]
    fn remove_pending_matching_keeps_the_order_of_the_rest() {
        let mut queue = queue(&[install(22), uninstall(18), install(16)]);

        let removed = queue.remove_pending_matching(|op| matches!(op, Operation::Install { .. }));

        assert_eq!(removed, vec![install(22), install(16)]);
        assert_eq!(queue.start_next(), [uninstall(18)]);
    }
}
