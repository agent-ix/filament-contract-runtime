//! RT acceptance of FSV's checked unit graph and normalized compound units.
#![cfg(feature = "exact")]

use filament_semantic_value::unit::UnitGraph;
use ix_trace_rs::trace;
use std::collections::BTreeMap;
#[path = "support/bounded.rs"]
mod bounded;
use bounded::{bounds, storage};

#[trace("TC-035", "FR-007-AC-13")]
#[test]
fn tc_035_fsv_compound_unit_debug_names_every_boxed_field() {
    let limits = bounds();
    let owner = storage();
    let graph =
        UnitGraph::from_checked_nodes(&BTreeMap::new(), &BTreeMap::new(), &limits, &owner).unwrap();
    let dimensionless = graph.compound_unit(&[], &limits, &owner).unwrap();
    assert_eq!(
        format!("{dimensionless:?}"),
        "CompoundUnit { terms: {}, dimension: Dimension({}) }"
    );
}
