// SPDX-License-Identifier: AGPL-3.0-or-later
//! Operating limits, independent of the admitted plan's semantic capacities.

use alloc::rc::Rc;
use core::{cell::RefCell, fmt};
use filament_exact::{
    Integer, Needed, NodeKey, PhysicalStop, Stop, StorageBudget, StorageClass, StorageLease,
    ValueArc, ValueLimits,
};
use ix_trace_rs::implements;

use super::{executor::source_node, ExecutionSite, Program};

/// Per-invocation operating limits supplied when building a monitor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StepBudget {
    /// Continuation dispatches plus shared supplied-membership events.
    pub work: u64,
    /// Maximum dimensions of individual native scalar or composite values.
    pub scalar: ValueLimits,
    /// Maximum live interpreter continuations.
    pub stack_frames: usize,
    /// Live operands, result addresses and construction elements.
    pub scratch_elements: usize,
    /// Live invocation workspace bytes.
    pub scratch_bytes: usize,
    /// Live canonical state and returned result bytes.
    pub retained_bytes: usize,
}

/// The operating resource that stopped an invocation before commit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StepResource {
    /// The next interpreter or membership work event.
    Work,
    /// A continuation would exceed the explicit stack.
    Stack,
    /// Operand, canonical result/slot or native membership element storage.
    ScratchElements,
    /// A representable allocation or native storage identity was unavailable.
    Storage,
}

/// A non-verdict operating stop; no transition may commit after it.
pub struct StepResourceStop {
    /// Resource that stopped progress.
    pub resource: StepResource,
    /// Configured ceiling, absent for an allocator/storage refusal.
    pub limit: Option<u128>,
    /// Successful use before the denied request.
    pub spent: u128,
    /// Denied additional request in that resource's native unit.
    pub requested: Integer,
    /// The selected expression or function whose next resource request was denied.
    pub site: Option<ExecutionSite>,
    pub(super) program: Option<ValueArc<Program>>,
}

impl StepResourceStop {
    /// Borrow the selected source identity when execution has identified a site.
    pub fn source_node(&self) -> Option<&NodeKey> {
        source_node(self.program.as_deref()?, self.site?)
    }

    pub(super) fn storage(requested: usize, site: Option<ExecutionSite>) -> Self {
        Self {
            resource: StepResource::Storage,
            limit: None,
            spent: 0,
            requested: Integer::from(requested),
            site,
            program: None,
        }
    }
}

impl fmt::Debug for StepResourceStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StepResourceStop")
            .field("resource", &self.resource)
            .field("limit", &self.limit)
            .field("spent", &self.spent)
            .field("requested", &self.requested)
            .field("site", &self.site)
            .finish_non_exhaustive()
    }
}

impl PartialEq for StepResourceStop {
    fn eq(&self, other: &Self) -> bool {
        self.resource == other.resource
            && self.limit == other.limit
            && self.spent == other.spent
            && self.requested == other.requested
            && self.site == other.site
            && match (&self.program, &other.program) {
                (Some(left), Some(right)) => ValueArc::ptr_eq(left, right),
                (None, None) => true,
                _ => false,
            }
    }
}

impl Eq for StepResourceStop {}

/// One retention owner shared by the monitor's state and all outstanding steps.
/// Replacing the operating ceiling moves the aggregate native lease while its
/// subleases continue to refer to this same owner.
pub(super) struct RetainedStorage {
    aggregate: Rc<RefCell<StorageLease>>,
}

/// A live part of the aggregate retention lease. It may outlive the Monitor.
pub(super) struct RetainedLease {
    aggregate: Rc<RefCell<StorageLease>>,
    bytes: u64,
}

impl RetainedStorage {
    pub(super) fn new(bound: u64) -> Result<Self, Stop> {
        let storage = StorageBudget::new(StorageClass::Retained, bound);
        Ok(Self {
            aggregate: Rc::new(RefCell::new(storage.reserve(0)?)),
        })
    }

    pub(super) fn reserve(&self, bytes: u64) -> Result<RetainedLease, Stop> {
        let mut aggregate = self.aggregate.borrow_mut();
        let total =
            aggregate
                .bytes()
                .checked_add(bytes)
                .ok_or(Stop::Physical(PhysicalStop::Capacity {
                    requested: Needed::Unrepresentable,
                }))?;
        aggregate.resize(total)?;
        Ok(RetainedLease {
            aggregate: Rc::clone(&self.aggregate),
            bytes,
        })
    }

    /// Re-admit the entire live total before swapping the native owner, so
    /// denial cannot change the old limit or forget returned step storage.
    #[implements("interface-003-AC-4")]
    pub(super) fn replace_bound(&self, bound: u64) -> Result<(), Stop> {
        let mut aggregate = self.aggregate.borrow_mut();
        let replacement =
            StorageBudget::new(StorageClass::Retained, bound).reserve(aggregate.bytes())?;
        *aggregate = replacement;
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn live(&self) -> u64 {
        self.aggregate.borrow().bytes()
    }
}

impl Drop for RetainedLease {
    fn drop(&mut self) {
        let mut aggregate = self.aggregate.borrow_mut();
        let remaining = aggregate.bytes().saturating_sub(self.bytes);
        // Reducing an admitted lease cannot encounter a storage denial.
        let _ = aggregate.resize(remaining);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ix_trace_rs::trace;

    // Exercises the outstanding-result lease clause of AC-4. The producer
    // integration suite additionally exercises Monitor state and Program identity.
    #[trace("interface-003-AC-4")]
    #[test]
    fn returned_step_lease_stays_on_current_owner_after_replacement() {
        let retained = RetainedStorage::new(10).unwrap();
        let state = retained.reserve(3).unwrap();
        let step = retained.reserve(5).unwrap();
        assert_eq!(retained.live(), 8);
        assert_eq!(
            retained.replace_bound(7),
            Err(Stop::Physical(PhysicalStop::WorkspaceLimit {
                class: StorageClass::Retained,
                bound: 7,
                requested: Needed::Exact(8)
            }))
        );
        let old_capacity = retained.reserve(2).unwrap();
        drop(old_capacity);
        retained.replace_bound(8).unwrap();
        assert!(retained.reserve(1).is_err());
        retained.replace_bound(9).unwrap();
        let one = retained.reserve(1).unwrap();
        assert!(retained.reserve(1).is_err());
        drop(step);
        assert_eq!(retained.live(), 4);
        let another = retained.reserve(5).unwrap();
        assert_eq!(retained.live(), 9);
        drop(one);
        drop(state);
        drop(another);
        assert_eq!(retained.live(), 0);
    }
}
