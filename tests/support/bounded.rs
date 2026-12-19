//! Finite shared limits for bounded runtime controls.
use filament_exact::{Bounds, Cancel, StorageBudget, StorageClass, ValueLimits};
pub(crate) const LIMITS: ValueLimits = ValueLimits {
    integer_bits: 16_384,
    decimal_digits: 4_096,
    scale_expansion: 4_096,
    text_input_bytes: 1_048_576,
    text_scalars: 1_048_576,
    normalized_scalars: 1_048_576,
    unit_edges: 16_384,
    value_occurrences: 1_048_576,
};
pub(crate) fn bounds() -> Bounds {
    Bounds::new(LIMITS, Cancel::new())
}
pub(crate) fn storage() -> StorageBudget {
    StorageBudget::new(StorageClass::Workspace, 128 * 1024 * 1024)
}
