use std::collections::VecDeque;
use std::iter;

use versi_backend::{InstallProgress, NodeVersion};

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
    running: Running,
    pending: VecDeque<Operation>,
}

#[derive(Debug, Default)]
enum Running {
    #[default]
    Idle,
    /// At least one install, in the order they started.
    Installs {
        first: Install,
        rest: Vec<Install>,
    },
    Uninstall(NodeVersion),
    SetDefault(NodeVersion),
}

#[derive(Debug)]
struct Install {
    version: NodeVersion,
    /// `None` until the backend reports any.
    progress: Option<InstallProgress>,
}

impl Install {
    fn new(version: NodeVersion) -> Self {
        Self {
            version,
            progress: None,
        }
    }
}

impl OperationQueue {
    /// Whether `operation` is queued or running.
    pub fn contains(&self, operation: &Operation) -> bool {
        self.pending.contains(operation) || self.running().any(|running| running == *operation)
    }

    pub fn has_pending_for_version(&self, version: NodeVersion) -> bool {
        self.pending.iter().any(|op| op.version() == version)
    }

    pub fn running(&self) -> impl Iterator<Item = Operation> {
        let exclusive = match self.running {
            Running::Idle | Running::Installs { .. } => None,
            Running::Uninstall(version) => Some(Operation::Uninstall { version }),
            Running::SetDefault(version) => Some(Operation::SetDefault { version }),
        };
        self.installs()
            .map(|install| Operation::Install {
                version: install.version,
            })
            .chain(exclusive)
    }

    fn installs(&self) -> impl Iterator<Item = &Install> {
        let (first, rest) = match &self.running {
            Running::Installs { first, rest } => (Some(first), rest.as_slice()),
            _ => (None, [].as_slice()),
        };
        first.into_iter().chain(rest)
    }

    pub fn active_operation_for(&self, version: NodeVersion) -> Option<Operation> {
        self.running().find(|op| op.version() == version)
    }

    /// The last progress the running install of `version` reported.
    pub fn install_progress(&self, version: NodeVersion) -> Option<&InstallProgress> {
        self.installs()
            .find(|install| install.version == version)?
            .progress
            .as_ref()
    }

    /// Records the progress of a running install; anything else has none to record.
    pub fn set_install_progress(&mut self, version: NodeVersion, progress: InstallProgress) {
        if let Running::Installs { first, rest } = &mut self.running
            && let Some(install) = iter::once(first)
                .chain(rest)
                .find(|install| install.version == version)
        {
            install.progress = Some(progress);
        }
    }

    /// How many operations are queued or running.
    pub fn len(&self) -> usize {
        self.pending.len() + self.running().count()
    }

    /// Queues `op` unless it is already queued or running. Returns whether it did.
    pub fn enqueue(&mut self, op: Operation) -> bool {
        let is_new = !self.contains(&op);
        if is_new {
            self.pending.push_back(op);
        }
        is_new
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
        let mut started = Vec::new();
        while let Some(&operation) = self.pending.front() {
            match (&mut self.running, operation) {
                (Running::Idle, Operation::Install { version }) => {
                    self.running = Running::Installs {
                        first: Install::new(version),
                        rest: Vec::new(),
                    };
                }
                (Running::Installs { rest, .. }, Operation::Install { version }) => {
                    rest.push(Install::new(version));
                }
                (Running::Idle, Operation::Uninstall { version }) => {
                    self.running = Running::Uninstall(version);
                }
                (Running::Idle, Operation::SetDefault { version }) => {
                    self.running = Running::SetDefault(version);
                }
                _ => break,
            }
            self.pending.pop_front();
            started.push(operation);
        }
        started
    }

    /// Ends `operation`. Returns whether it was running; if not, nothing changes.
    pub fn complete(&mut self, operation: &Operation) -> bool {
        match (&mut self.running, *operation) {
            (Running::Installs { first, rest }, Operation::Install { version }) => {
                if let Some(index) = rest.iter().position(|install| install.version == version) {
                    rest.remove(index);
                } else if first.version != version {
                    return false;
                } else if rest.is_empty() {
                    self.running = Running::Idle;
                } else {
                    *first = rest.remove(0);
                }
            }
            (Running::Uninstall(running), Operation::Uninstall { version })
            | (Running::SetDefault(running), Operation::SetDefault { version })
                if *running == version =>
            {
                self.running = Running::Idle;
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{Operation, OperationQueue};
    use versi_backend::{InstallProgress, NodeVersion};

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
    fn installs_can_finish_in_any_order_before_the_exclusive_behind_them() {
        let mut queue = queue(&[
            install(24),
            install(22),
            install(20),
            install(18),
            install(16),
            uninstall(14),
        ]);
        queue.start_next();

        for (finished, still_running) in [
            (20, vec![install(24), install(22), install(18), install(16)]),
            (24, vec![install(22), install(18), install(16)]),
            (16, vec![install(22), install(18)]),
            (22, vec![install(18)]),
        ] {
            queue.complete(&install(finished));
            assert_eq!(queue.running().collect::<Vec<_>>(), still_running);
            assert_eq!(queue.start_next(), []);
        }

        queue.complete(&install(18));
        assert_eq!(queue.start_next(), [uninstall(14)]);
    }

    #[test]
    fn an_operation_already_queued_or_running_is_refused() {
        let mut queue = queue(&[install(22), uninstall(18)]);
        assert!(!queue.enqueue(install(22)));
        assert!(!queue.enqueue(uninstall(18)));

        queue.start_next();
        assert!(!queue.enqueue(install(22)));

        queue.complete(&install(22));
        queue.start_next();
        assert!(!queue.enqueue(uninstall(18)));
        assert_eq!(queue.len(), 1);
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
    fn a_finished_install_takes_only_its_own_progress_with_it() {
        let (done, other) = (NodeVersion::new(22, 0, 0), NodeVersion::new(20, 0, 0));
        let mut queue = queue(&[install(22), install(20), uninstall(18)]);
        queue.start_next();
        queue.set_install_progress(done, InstallProgress::Configuring);
        queue.set_install_progress(other, InstallProgress::Extracting);

        assert!(queue.complete(&install(22)));
        assert!(!queue.complete(&install(22)));
        queue.set_install_progress(done, InstallProgress::Configuring);

        assert_eq!(queue.install_progress(done), None);
        assert_eq!(
            queue.install_progress(other),
            Some(&InstallProgress::Extracting)
        );
        assert_eq!(queue.start_next(), []);

        queue.enqueue(install(22));
        queue.complete(&install(20));
        queue.start_next();
        queue.complete(&uninstall(18));
        assert_eq!(queue.start_next(), [install(22)]);
        assert_eq!(queue.install_progress(done), None);
    }

    #[test]
    fn remove_pending_matching_keeps_the_order_of_the_rest() {
        let mut queue = queue(&[install(22), uninstall(18), install(16)]);

        let removed = queue.remove_pending_matching(|op| matches!(op, Operation::Install { .. }));

        assert_eq!(removed, vec![install(22), install(16)]);
        assert_eq!(queue.start_next(), [uninstall(18)]);
    }
}
