//! The runtime function boundary consumes the FSV checker and exact values directly.
#![cfg(feature = "exact")]

use filament_contract_runtime::exact::{
    Body, BodyStep, CheckMode, CheckedPackage, CheckingLimits, Frame, FunctionDeclaration,
    PackageDeclarations,
};
use filament_exact::{Outcome, Value, ValueType};
use filament_semantic_value::declaration::TypeEnvironment;
use filament_semantic_value::object_closure::ObjectClosure;
use ix_trace_rs::trace;

#[path = "support/bounded.rs"]
mod bounded;
use bounded::{bounds, storage};

fn identity_package() -> CheckedPackage {
    PackageDeclarations {
        types: TypeEnvironment::default(),
        functions: vec![FunctionDeclaration {
            name: "identity".into(),
            parameters: vec![("value".into(), ValueType::Boolean)],
            result: ValueType::Boolean,
            ieee_requirements: Vec::new(),
            integer_division_consumers: Vec::new(),
            measure_discharged: true,
            body: Body::new(0, |mut values| {
                move |_: &Frame<'_, '_>, _: Option<Value>| {
                    BodyStep::Return(Outcome::Completed(values.remove(0)))
                }
            }),
        }],
    }
    .check(
        CheckMode::Linked,
        CheckingLimits::default(),
        &bounds(),
        &storage(),
    )
    .expect("a linked identity function admits")
}

#[trace("TC-194", "FR-273-AC-2")]
#[test]
fn function_application_accepts_exact_value_and_fsv_environment() {
    let package = identity_package();
    let result = package
        .call(
            "identity",
            vec![Value::Boolean(true)],
            &ObjectClosure::default(),
            &bounds(),
            &storage(),
        )
        .expect("admitted call");
    assert!(matches!(
        result.outcome,
        Outcome::Completed(Value::Boolean(true))
    ));
}
