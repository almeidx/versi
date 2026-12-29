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

/// Installs run concurrently, unless the backend holds a single version; uninstall and
/// set-default are exclusive and run one at a time while no install is active. Pending
/// operations start in the order they were queued.
///
/// A quick action queues its steps as a batch; the first one that fails takes the steps that
/// have not started with it.
#[derive(Debug)]
pub struct OperationQueue {
    /// Whether each install replaces the previous one, so that two must never overlap.
    single_version: bool,
    running: Running,
    pending: VecDeque<Step>,
    /// Read only while a step is claimed by the batch: that alone says one is in progress.
    batch: Batch,
}

#[derive(Debug, Clone, Copy)]
struct Step {
    operation: Operation,
    claim: Claim,
}

/// What a step was queued for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Claim {
    /// Runs whatever becomes of the batch: the user asked for it on its own, it is the only
    /// step of a quick action, or it was running when its batch was cancelled.
    User,
    /// The batch alone, which takes the step with it when it is cancelled.
    Batch,
    Both,
}

impl Claim {
    fn in_batch(self) -> bool {
        matches!(self, Self::Batch | Self::Both)
    }
}

/// The quick actions in progress, tracked as one unit.
#[derive(Debug, Default)]
struct Batch {
    label: &'static str,
    /// How many of its steps have finished.
    done: usize,
}

/// How far the batch is.
#[derive(Debug, PartialEq, Eq)]
pub struct BatchProgress {
    /// Shown in the status bar, e.g. "Updating".
    pub label: &'static str,
    pub done: usize,
    /// Always more than `done`: a batch ends with its last step.
    pub total: usize,
}

#[derive(Debug)]
enum Running {
    Idle,
    /// At least one install, in the order they started.
    Installs {
        first: Install,
        rest: Vec<Install>,
    },
    Uninstall {
        version: NodeVersion,
        claim: Claim,
    },
    SetDefault {
        version: NodeVersion,
        claim: Claim,
    },
}

#[derive(Debug)]
struct Install {
    version: NodeVersion,
    claim: Claim,
    /// `None` until the backend reports any.
    progress: Option<InstallProgress>,
}

impl Install {
    fn new(version: NodeVersion, claim: Claim) -> Self {
        Self {
            version,
            claim,
            progress: None,
        }
    }
}

impl OperationQueue {
    /// An empty queue for a backend whose `VersionManager::single_version` is `single_version`.
    pub fn new(single_version: bool) -> Self {
        Self {
            single_version,
            running: Running::Idle,
            pending: VecDeque::new(),
            batch: Batch::default(),
        }
    }

    /// Whether `operation` is queued or running.
    #[cfg(test)]
    pub fn contains(&self, operation: &Operation) -> bool {
        self.steps().any(|step| step.operation == *operation)
    }

    pub fn has_pending_for_version(&self, version: NodeVersion) -> bool {
        self.pending
            .iter()
            .any(|step| step.operation.version() == version)
    }

    /// The versions that the running and queued set-defaults will make the default, in order.
    pub fn coming_defaults(&self) -> impl Iterator<Item = NodeVersion> {
        self.steps().filter_map(|step| match step.operation {
            Operation::SetDefault { version } => Some(version),
            _ => None,
        })
    }

    pub fn running(&self) -> impl Iterator<Item = Operation> {
        self.running_steps().map(|step| step.operation)
    }

    fn running_steps(&self) -> impl Iterator<Item = Step> {
        let exclusive = match self.running {
            Running::Idle | Running::Installs { .. } => None,
            Running::Uninstall { version, claim } => Some(Step {
                operation: Operation::Uninstall { version },
                claim,
            }),
            Running::SetDefault { version, claim } => Some(Step {
                operation: Operation::SetDefault { version },
                claim,
            }),
        };
        self.installs()
            .map(|install| Step {
                operation: Operation::Install {
                    version: install.version,
                },
                claim: install.claim,
            })
            .chain(exclusive)
    }

    /// The steps that have not finished.
    fn steps(&self) -> impl Iterator<Item = Step> {
        self.running_steps().chain(self.pending.iter().copied())
    }

    /// The claims on the steps that have not finished.
    fn claims_mut(&mut self) -> impl Iterator<Item = (Operation, &mut Claim)> {
        let (installs, exclusive) = match &mut self.running {
            Running::Idle => (None, None),
            Running::Installs { first, rest } => (Some(iter::once(first).chain(rest)), None),
            Running::Uninstall { version, claim } => {
                let operation = Operation::Uninstall { version: *version };
                (None, Some((operation, claim)))
            }
            Running::SetDefault { version, claim } => {
                let operation = Operation::SetDefault { version: *version };
                (None, Some((operation, claim)))
            }
        };
        let installs = installs.into_iter().flatten().map(|install| {
            let operation = Operation::Install {
                version: install.version,
            };
            (operation, &mut install.claim)
        });
        let pending = self
            .pending
            .iter_mut()
            .map(|step| (step.operation, &mut step.claim));
        installs.chain(exclusive).chain(pending)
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

    /// The quick actions in progress, if any.
    pub fn batch(&self) -> Option<BatchProgress> {
        let left = self.steps().filter(|step| step.claim.in_batch()).count();
        let Batch { label, done } = self.batch;
        (left > 0).then_some(BatchProgress {
            label,
            done,
            total: done + left,
        })
    }

    /// Queues an operation the user asked for on its own.
    pub fn enqueue(&mut self, operation: Operation) {
        self.claim(operation, Claim::User);
    }

    /// Queues the steps of a quick action, which join the batch in progress or start one under
    /// `label`. No other step depends on a single one, so that is queued on its own.
    pub fn enqueue_batch(&mut self, label: &'static str, steps: Vec<Operation>) {
        let claim = if steps.len() > 1 {
            if self.batch().is_none() {
                self.batch = Batch { label, done: 0 };
            }
            Claim::Batch
        } else {
            Claim::User
        };
        for operation in steps {
            self.claim(operation, claim);
        }
    }

    /// Queues `operation`, or adds `claim` to it when it is already queued or running. The last
    /// set-default decides the default, so one that another follows is queued again.
    fn claim(&mut self, operation: Operation, claim: Claim) {
        let overridden = matches!(operation, Operation::SetDefault { version }
            if self.coming_defaults().last() != Some(version));
        if !overridden
            && let Some((_, held)) = self
                .claims_mut()
                .filter(|(other, _)| *other == operation)
                .last()
        {
            if *held != claim {
                *held = Claim::Both;
            }
        } else {
            self.pending.push_back(Step { operation, claim });
        }
    }

    /// Ends the batch, dropping the steps only it asked for that have not started. Returns how
    /// many those were.
    pub fn cancel_batch(&mut self) -> usize {
        let queued = self.pending.len();
        self.pending.retain(|step| step.claim != Claim::Batch);
        for (_, claim) in self.claims_mut() {
            *claim = Claim::User;
        }
        queued - self.pending.len()
    }

    /// Makes active, and returns, what may start now: every install at the front of the
    /// queue, or, when no install is running, the exclusive operation at the front. With a
    /// single-version backend an install is exclusive too.
    pub fn start_next(&mut self) -> Vec<Operation> {
        let mut started = Vec::new();
        while let Some(&Step { operation, claim }) = self.pending.front() {
            match (&mut self.running, operation) {
                (Running::Idle, Operation::Install { version }) => {
                    self.running = Running::Installs {
                        first: Install::new(version, claim),
                        rest: Vec::new(),
                    };
                }
                (Running::Installs { rest, .. }, Operation::Install { version })
                    if !self.single_version =>
                {
                    rest.push(Install::new(version, claim));
                }
                (Running::Idle, Operation::Uninstall { version }) => {
                    self.running = Running::Uninstall { version, claim };
                }
                (Running::Idle, Operation::SetDefault { version }) => {
                    self.running = Running::SetDefault { version, claim };
                }
                _ => break,
            }
            self.pending.pop_front();
            started.push(operation);
        }
        started
    }

    /// Ends `operation`, which succeeded. Returns whether it was running; if not, nothing
    /// changes.
    pub fn complete(&mut self, operation: &Operation) -> bool {
        let Some(claim) = self.end(operation) else {
            return false;
        };
        if claim.in_batch() {
            self.batch.done += 1;
        }
        true
    }

    /// Ends `operation`, which failed, and cancels the batch if it was a step of it. Returns
    /// how many steps that dropped. Nothing changes if `operation` was not running.
    pub fn fail(&mut self, operation: &Operation) -> usize {
        if self.end(operation).is_some_and(Claim::in_batch) {
            self.cancel_batch()
        } else {
            0
        }
    }

    /// Takes `operation` out of the running ones. Returns its claim if it was one of them.
    fn end(&mut self, operation: &Operation) -> Option<Claim> {
        let ended = operation.version();
        match (&mut self.running, operation) {
            (Running::Installs { first, rest }, Operation::Install { .. }) => {
                if let Some(index) = rest.iter().position(|install| install.version == ended) {
                    return Some(rest.remove(index).claim);
                }
                if first.version != ended {
                    return None;
                }
                let claim = first.claim;
                if rest.is_empty() {
                    self.running = Running::Idle;
                } else {
                    *first = rest.remove(0);
                }
                Some(claim)
            }
            (&mut Running::Uninstall { version, claim }, Operation::Uninstall { .. })
            | (&mut Running::SetDefault { version, claim }, Operation::SetDefault { .. })
                if version == ended =>
            {
                self.running = Running::Idle;
                Some(claim)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{BatchProgress, Operation, OperationQueue};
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
        let mut queue = OperationQueue::new(false);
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
        queue.enqueue(install(22));
        queue.enqueue(uninstall(18));
        assert_eq!(queue.len(), 2);

        queue.start_next();
        queue.enqueue(install(22));
        assert_eq!(queue.len(), 2);

        queue.complete(&install(22));
        queue.start_next();
        queue.enqueue(uninstall(18));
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
    fn cancelling_a_batch_keeps_the_order_of_the_rest() {
        let mut queue = queue(&[uninstall(18)]);
        queue.enqueue_batch("Updating", vec![install(22), uninstall(20)]);
        queue.enqueue(uninstall(16));

        assert_eq!(queue.cancel_batch(), 2);

        assert_eq!(queue.start_next(), [uninstall(18)]);
        queue.complete(&uninstall(18));
        assert_eq!(queue.start_next(), [uninstall(16)]);
        assert_eq!(queue.len(), 1);
    }

    #[test]
    fn batch_progress_counts_each_step_once_until_the_last_one_ends_the_batch() {
        let progress = |done, total| {
            Some(BatchProgress {
                label: "Updating",
                done,
                total,
            })
        };
        let mut queue = queue(&[install(22)]);
        queue.start_next();

        queue.enqueue_batch("Updating", vec![install(22), uninstall(20)]);
        assert_eq!(queue.batch(), progress(0, 2));
        queue.enqueue(install(16));
        queue.enqueue_batch("Removing", vec![uninstall(20), uninstall(18)]);
        assert_eq!(queue.batch(), progress(0, 3));

        for (step, expected) in [
            (install(22), progress(1, 3)),
            (uninstall(20), progress(2, 3)),
            (install(16), progress(2, 3)),
            (uninstall(18), None),
        ] {
            queue.start_next();
            assert!(queue.complete(&step));
            assert_eq!(queue.batch(), expected);
        }
    }

    #[test]
    fn a_new_batch_starts_its_own_count_under_its_own_label() {
        let mut queue = OperationQueue::new(false);
        queue.enqueue_batch("Updating", vec![install(22), uninstall(20)]);
        queue.start_next();
        queue.complete(&install(22));
        queue.cancel_batch();

        queue.enqueue_batch("Removing", vec![uninstall(18), uninstall(16)]);

        let expected = BatchProgress {
            label: "Removing",
            done: 0,
            total: 2,
        };
        assert_eq!(queue.batch(), Some(expected));
    }

    #[test]
    fn a_quick_action_with_a_single_step_outlives_the_batch_in_progress() {
        let mut queue = OperationQueue::new(false);
        queue.enqueue_batch("Updating", vec![install(22), uninstall(20)]);
        queue.start_next();
        queue.enqueue_batch("Removing", vec![uninstall(18)]);

        assert_eq!(queue.fail(&install(22)), 1);

        assert_eq!(queue.start_next(), [uninstall(18)]);
    }

    #[test]
    fn a_step_that_outlives_its_cancelled_batch_does_not_count_in_the_next_one() {
        let mut queue = OperationQueue::new(false);
        queue.enqueue_batch("Updating", vec![install(22), uninstall(20)]);
        queue.start_next();
        queue.cancel_batch();
        queue.enqueue_batch("Removing", vec![uninstall(18), uninstall(16)]);

        assert_eq!(queue.fail(&install(22)), 0);

        let batch = queue.batch().expect("the second batch goes on");
        assert_eq!((batch.done, batch.total), (0, 2));
        assert_eq!(queue.start_next(), [uninstall(18)]);
    }
}
