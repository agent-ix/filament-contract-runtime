// SPDX-License-Identifier: AGPL-3.0-or-later
//! The stop-carrying short-circuit Boolean connective.
//!
//! The kernel owns eager Boolean evaluation. Generated oracles use this
//! runtime-owned lazy connective to preserve first-stop semantics.

use filament_exact::{evaluate_boolean, BooleanConnective, Bounds, Outcome, StorageBudget};
use ix_trace_rs::implements;

/// A short-circuiting Boolean connective kind: `and`, `or` or `implies`.
///
/// Unlike `filament_exact::BooleanConnective`, the right operand is evaluated lazily and may
/// itself stop; see [`evaluate_boolean_short_circuit`].
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ShortCircuitConnective {
    /// `a and b`.
    And,
    /// `a or b`.
    Or,
    /// `a implies b`.
    Implies,
}

/// Decide a short-circuiting connective whose right operand may stop.
/// The kernel admits the completed left operand before selecting or evaluating
/// a right operand. A stopped right operand is returned unchanged.
#[implements(
    "FR-011-AC-3",
    "FR-011-AC-8",
    "FR-006-AC-3",
    "FR-006-AC-4",
    "FR-010-AC-1",
    "FR-010-AC-6"
)]
pub fn evaluate_boolean_short_circuit(
    connective: ShortCircuitConnective,
    left: bool,
    right: impl FnOnce() -> Outcome<bool>,
    bounds: &Bounds,
    _storage: &StorageBudget,
) -> Outcome<bool> {
    let left = match evaluate_boolean(BooleanConnective::And(left, true), bounds) {
        Outcome::Completed(left) => left,
        Outcome::Stopped(stop) => return Outcome::Stopped(stop),
    };
    let decided = match connective {
        ShortCircuitConnective::And if !left => Some(false),
        ShortCircuitConnective::Or if left => Some(true),
        ShortCircuitConnective::Implies if !left => Some(true),
        ShortCircuitConnective::And
        | ShortCircuitConnective::Or
        | ShortCircuitConnective::Implies => None,
    };
    let eager = match decided {
        Some(result) => BooleanConnective::And(result, true),
        None => {
            let right = match right() {
                Outcome::Completed(result) => result,
                Outcome::Stopped(stop) => return Outcome::Stopped(stop),
            };
            match connective {
                ShortCircuitConnective::And => BooleanConnective::And(left, right),
                ShortCircuitConnective::Or => BooleanConnective::Or(left, right),
                ShortCircuitConnective::Implies => BooleanConnective::Implies(left, right),
            }
        }
    };
    evaluate_boolean(eager, bounds)
}
