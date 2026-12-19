//! Bounded exact generated-body scheduler consumer controls.
#![cfg(feature = "exact")]
#[path = "support/bounded.rs"]
mod bounded;
use bounded::{bounds, storage};
use filament_contract_runtime::exact::{
    plan_call, plan_evaluation, Body, BodyStep, CheckCause, CheckMode, CheckRefusal,
    CheckedPackage, CheckingLimits, EvaluationRefusal, Frame, FunctionDeclaration, InputRefusal,
    Location, Origin, PackageDeclarations,
};
use filament_contract_runtime::scalar::{
    negotiate_ieee, negotiate_integer_division, IeeeBackendCapabilities, IeeeDisposition,
    IeeeItemRequirement, IeeeUnsupportedCause, IntegerDivisionConsumer, IntegerDivisionDisposition,
};
use filament_exact::{
    CancelCause, CardinalityBound, CheckedInvariantCause, CollectionKind, CollectionType,
    IeeeOperationKind, IeeeWidth, Integer, Outcome, PhysicalStop, Refusal, RoundingMode,
    SemanticStop, Stop, StorageBudget, StorageClass, Undefined, Value, ValueType,
};
use filament_semantic_value::object_closure::ObjectClosure;
use ix_trace_rs::trace;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn stopped(cause: CheckedInvariantCause) -> Stop {
    Stop::Semantic(SemanticStop::Refused(Refusal::CheckedInvariant { cause }))
}
fn one_step<F>(run: F) -> Body
where
    F: for<'a, 'm> Fn(&Frame<'a, 'm>, Vec<Value>) -> Outcome<Value> + 'static,
{
    let run = Rc::new(run);
    Body::new(0, move |arguments| {
        let run = Rc::clone(&run);
        let mut args = Some(arguments);
        move |frame: &Frame<'_, '_>, _: Option<Value>| {
            BodyStep::Return(run(frame, args.take().expect("one transition")))
        }
    })
}
fn declaration(
    name: &str,
    parameters: Vec<(String, ValueType)>,
    result: ValueType,
    body: Body,
) -> FunctionDeclaration {
    FunctionDeclaration {
        name: name.into(),
        parameters,
        result,
        ieee_requirements: vec![],
        integer_division_consumers: vec![],
        measure_discharged: true,
        body,
    }
}
fn checked(functions: Vec<FunctionDeclaration>) -> CheckedPackage {
    PackageDeclarations {
        types: Default::default(),
        functions,
    }
    .check(
        CheckMode::Linked,
        CheckingLimits::default(),
        &bounds(),
        &storage(),
    )
    .unwrap()
}
fn identity() -> FunctionDeclaration {
    declaration(
        "identity",
        vec![("x".into(), ValueType::Boolean)],
        ValueType::Boolean,
        one_step(|_, mut arguments| Outcome::Completed(arguments.remove(0))),
    )
}
fn literal() -> Body {
    one_step(|_, _| Outcome::Completed(Value::Boolean(true)))
}
fn expect_check_refusals(result: Result<CheckedPackage, Vec<CheckRefusal>>) -> Vec<CheckRefusal> {
    match result {
        Err(refusals) => refusals,
        Ok(_) => panic!("expected check refusal"),
    }
}

#[test]
#[trace("TC-194", "FR-273-AC-1", "FR-273-AC-6")]
fn kernel_mode_refuses_before_application() {
    let refusals = expect_check_refusals(
        PackageDeclarations {
            types: Default::default(),
            functions: vec![identity()],
        }
        .check(
            CheckMode::Kernel,
            CheckingLimits::default(),
            &bounds(),
            &storage(),
        ),
    );
    assert_eq!(refusals.len(), 1);
    assert_eq!(refusals[0].cause, CheckCause::UnsupportedCheckMode);
}

#[test]
#[trace("TC-194", "FR-273-AC-1", "FR-273-AC-2", "FR-273-AC-3")]
fn input_refusals_precede_body_and_admitted_call_completes() {
    let entered = Rc::new(Cell::new(0));
    let body = Rc::clone(&entered);
    let package = checked(vec![declaration(
        "identity",
        vec![("x".into(), ValueType::Boolean)],
        ValueType::Boolean,
        one_step(move |_, mut args| {
            body.set(body.get() + 1);
            Outcome::Completed(args.remove(0))
        }),
    )]);
    let objects = ObjectClosure::default();
    let limits = bounds();
    let owner = storage();
    let refusal = package
        .call("identity", vec![], &objects, &limits, &owner)
        .unwrap_err();
    assert_eq!(
        refusal,
        InputRefusal::Arity {
            declared: 1,
            supplied: 0
        }
    );
    assert_eq!(refusal.code(), "invalid_runtime_input");
    assert_eq!(refusal.cause(), "wrong-value-kind");
    assert_eq!(
        package
            .call(
                "identity",
                vec![Value::Integer(Integer::one())],
                &objects,
                &limits,
                &owner
            )
            .unwrap_err(),
        InputRefusal::WrongValueKind { parameter: 0 }
    );
    assert_eq!(
        package
            .call("missing", vec![], &objects, &limits, &owner)
            .unwrap_err(),
        InputRefusal::UnknownFunction("missing".into())
    );
    assert_eq!(entered.get(), 0);
    assert_eq!(owner.live(), 0);
    assert!(plan_call(
        &package,
        "identity",
        &[Value::Boolean(false)],
        &objects,
        &limits,
        &owner
    )
    .is_ok());
    assert_eq!(entered.get(), 0);
    let result = package
        .call(
            "identity",
            vec![Value::Boolean(false)],
            &objects,
            &limits,
            &owner,
        )
        .unwrap();
    assert!(matches!(
        result.outcome,
        Outcome::Completed(Value::Boolean(false))
    ));
    assert!(result.location.is_none());
    assert!(result.losses.is_empty());
    assert_eq!(entered.get(), 1);
    assert_eq!(owner.live(), 0);
}

#[test]
#[trace("TC-194", "FR-273-AC-2", "FR-273-AC-3")]
fn bytes_and_unavailable_sequence_positions_are_admitted() {
    let limits = bounds();
    let owner = storage();
    let sequence = || {
        CollectionType::new(
            CollectionKind::Sequence,
            ValueType::Integer,
            Some(CardinalityBound::at_most(3)),
        )
    };
    let ty = || ValueType::collection(sequence(), &limits, &owner).unwrap();
    let package = checked(vec![
        declaration(
            "bytes",
            vec![("x".into(), ValueType::Bytes)],
            ValueType::Boolean,
            literal(),
        ),
        declaration(
            "sequence",
            vec![("x".into(), ty())],
            ty(),
            one_step(|_, mut args| Outcome::Completed(args.remove(0))),
        ),
    ]);
    let objects = ObjectClosure::default();
    assert!(plan_call(
        &package,
        "bytes",
        &[Value::bytes(&[1, 2, 3], &limits, &owner).unwrap()],
        &objects,
        &limits,
        &owner
    )
    .is_ok());
    assert!(matches!(
        package.call(
            "sequence",
            vec![Value::UnavailableSequenceOccurrence],
            &objects,
            &limits,
            &owner
        ),
        Err(InputRefusal::WrongValueKind { parameter: 0 })
    ));
    let value = filament_exact::form_collection(
        &sequence(),
        vec![
            Value::Integer(Integer::from(1_i64)),
            Value::UnavailableSequenceOccurrence,
            Value::Integer(Integer::from(2_i64)),
        ],
        &limits,
        &owner,
    )
    .completed()
    .unwrap();
    let result = package
        .call("sequence", vec![value], &objects, &limits, &owner)
        .unwrap();
    let Outcome::Completed(Value::Collection(returned)) = result.outcome else {
        panic!("admitted sequence")
    };
    let [Value::Integer(first), Value::UnavailableSequenceOccurrence, Value::Integer(last)] =
        returned.elements()
    else {
        panic!("three positions must survive")
    };
    assert_eq!(first, &Integer::from(1_i64));
    assert_eq!(last, &Integer::from(2_i64));
}

#[test]
#[trace("TC-194", "FR-273-AC-8", "FR-278-AC-1")]
fn moved_package_keeps_its_expression_and_foreign_package_refuses() {
    let limits = bounds();
    let owner = storage();
    let objects = ObjectClosure::default();
    let package = checked(vec![]);
    let expression = package
        .check_expression(vec![], ValueType::Boolean, literal(), &limits, &owner)
        .unwrap();
    let package = Rc::new(package);
    assert!(plan_evaluation(&package, &expression, &[], &objects, &limits, &owner).is_ok());
    assert!(matches!(
        package
            .evaluate(&expression, vec![], &objects, &limits, &owner)
            .unwrap()
            .outcome,
        Outcome::Completed(Value::Boolean(true))
    ));
    drop(package);
    let other = checked(vec![]);
    assert_eq!(
        plan_evaluation(&other, &expression, &[], &objects, &limits, &owner),
        Err(EvaluationRefusal::ForeignExpression)
    );
    assert!(
        matches!(other.evaluate(&expression, vec![], &objects, &limits, &owner).unwrap().outcome,
        Outcome::Stopped(stop) if stop == stopped(CheckedInvariantCause::ForeignCheckedExpression))
    );
}

fn parent_body(child: &'static str, invalid: bool, resumed: Rc<Cell<bool>>) -> Body {
    Body::new(256, move |_| {
        let resumed = Rc::clone(&resumed);
        let mut first = true;
        move |_: &Frame<'_, '_>, completed: Option<Value>| {
            if first {
                first = false;
                BodyStep::Call {
                    function: child.to_owned(),
                    arguments: if invalid {
                        vec![Value::Integer(Integer::one())]
                    } else {
                        vec![]
                    },
                }
            } else {
                resumed.set(true);
                BodyStep::Return(Outcome::Completed(completed.expect("child result")))
            }
        }
    })
}

#[test]
#[trace("TC-194", "FR-273-AC-8", "FR-273-AC-11", "FR-278-AC-1")]
fn invalid_child_or_missing_function_does_not_enter_child_or_resume_parent() {
    for (name, invalid, cause) in [
        (
            "child",
            false,
            CheckedInvariantCause::GeneratedArgumentShapeMismatch,
        ),
        (
            "child",
            true,
            CheckedInvariantCause::GeneratedArgumentShapeMismatch,
        ),
        (
            "missing",
            false,
            CheckedInvariantCause::UnknownCheckedFunction,
        ),
    ] {
        let resumed = Rc::new(Cell::new(false));
        let entered = Rc::new(Cell::new(false));
        let flag = Rc::clone(&entered);
        let package = checked(vec![
            declaration(
                "parent",
                vec![],
                ValueType::Boolean,
                parent_body(name, invalid, Rc::clone(&resumed)),
            ),
            declaration(
                "child",
                vec![("x".into(), ValueType::Boolean)],
                ValueType::Boolean,
                one_step(move |_, _| {
                    flag.set(true);
                    Outcome::Completed(Value::Boolean(true))
                }),
            ),
        ]);
        let owner = storage();
        let result = package
            .call(
                "parent",
                vec![],
                &ObjectClosure::default(),
                &bounds(),
                &owner,
            )
            .unwrap();
        assert!(matches!(result.outcome, Outcome::Stopped(stop) if stop == stopped(cause)));
        assert!(!entered.get());
        assert!(!resumed.get());
        assert_eq!(owner.live(), 0);
    }
}

#[test]
#[trace("TC-194", "FR-273-AC-10", "FR-273-AC-11", "FR-010-AC-1")]
fn child_stop_and_cancellation_after_entry_do_not_resume_parent() {
    for cancel in [false, true] {
        let resumed = Rc::new(Cell::new(false));
        let entered = Rc::new(Cell::new(false));
        let flag = Rc::clone(&entered);
        let package = checked(vec![
            declaration(
                "parent",
                vec![],
                ValueType::Boolean,
                parent_body("child", false, Rc::clone(&resumed)),
            ),
            declaration(
                "child",
                vec![],
                ValueType::Boolean,
                one_step(move |frame, _| {
                    flag.set(true);
                    if cancel {
                        frame.bounds().cancel().cancel(CancelCause::Deadline);
                        Outcome::Completed(Value::Boolean(true))
                    } else {
                        Outcome::Stopped(Stop::Semantic(SemanticStop::Undefined(
                            Undefined::DivisionByZero,
                        )))
                    }
                }),
            ),
        ]);
        let owner = storage();
        let result = package
            .call(
                "parent",
                vec![],
                &ObjectClosure::default(),
                &bounds(),
                &owner,
            )
            .unwrap();
        let expected = if cancel {
            Stop::Cancelled {
                cause: CancelCause::Deadline,
            }
        } else {
            Stop::Semantic(SemanticStop::Undefined(Undefined::DivisionByZero))
        };
        assert!(matches!(result.outcome, Outcome::Stopped(stop) if stop == expected));
        assert!(entered.get());
        assert!(!resumed.get());
        assert_eq!(owner.live(), 0);
    }
}

#[test]
#[trace("TC-194", "FR-273-AC-9", "FR-010-AC-6")]
fn entry_cancellation_preserves_original_cause_and_skips_factory() {
    let entered = Rc::new(Cell::new(false));
    let flag = Rc::clone(&entered);
    let package = checked(vec![declaration(
        "f",
        vec![],
        ValueType::Boolean,
        Body::new(0, move |_| {
            flag.set(true);
            |_: &Frame<'_, '_>, _: Option<Value>| {
                BodyStep::Return(Outcome::Completed(Value::Boolean(true)))
            }
        }),
    )]);
    let limits = bounds();
    let owner = storage();
    limits.cancel().cancel(CancelCause::Requested);
    limits.cancel().cancel(CancelCause::Deadline);
    let result = package
        .call("f", vec![], &ObjectClosure::default(), &limits, &owner)
        .unwrap();
    assert!(matches!(
        result.outcome,
        Outcome::Stopped(Stop::Cancelled {
            cause: CancelCause::Requested
        })
    ));
    assert!(!entered.get());
    assert_eq!(owner.live(), 0);
    assert!(matches!(
        package
            .call("f", vec![], &ObjectClosure::default(), &bounds(), &owner)
            .unwrap()
            .outcome,
        Outcome::Completed(_)
    ));
    assert!(entered.get());
}

#[test]
#[trace("TC-194", "FR-273-AC-9", "FR-273-AC-11")]
fn state_admission_exact_fit_then_one_over_and_retry() {
    let factory_calls = Rc::new(Cell::new(0));
    let observed = Rc::new(Cell::new(0_u64));
    let resumed = Rc::new(Cell::new(false));
    let count = Rc::clone(&factory_calls);
    let measured = Rc::clone(&observed);
    let package = checked(vec![
        declaration(
            "parent",
            vec![],
            ValueType::Boolean,
            parent_body("child", false, Rc::clone(&resumed)),
        ),
        declaration(
            "child",
            vec![],
            ValueType::Boolean,
            Body::new(512, move |_| {
                count.set(count.get() + 1);
                let measured = Rc::clone(&measured);
                move |frame: &Frame<'_, '_>, _: Option<Value>| {
                    measured.set(frame.storage().live());
                    BodyStep::Return(Outcome::Completed(Value::Boolean(true)))
                }
            }),
        ),
    ]);
    let limits = bounds();
    let objects = ObjectClosure::default();
    let generous = storage();
    assert!(matches!(
        package
            .call("parent", vec![], &objects, &limits, &generous)
            .unwrap()
            .outcome,
        Outcome::Completed(_)
    ));
    let needed = observed.get();
    assert!(needed > 512);
    assert!(resumed.replace(false));
    assert_eq!(generous.live(), 0);
    let exact = StorageBudget::new(StorageClass::Pending, needed);
    let short = StorageBudget::new(StorageClass::Pending, needed - 1);
    assert!(matches!(
        package
            .call("parent", vec![], &objects, &limits, &exact)
            .unwrap()
            .outcome,
        Outcome::Completed(_)
    ));
    assert!(resumed.replace(false));
    assert!(matches!(
        package
            .call("parent", vec![], &objects, &limits, &short)
            .unwrap()
            .outcome,
        Outcome::Stopped(Stop::Physical(PhysicalStop::WorkspaceLimit {
            class: StorageClass::Pending,
            ..
        }))
    ));
    assert_eq!(factory_calls.get(), 2);
    assert!(!resumed.get());
    assert_eq!(short.live(), 0);
    assert_eq!(exact.live(), 0);
    assert!(matches!(
        package
            .call("parent", vec![], &objects, &limits, &exact)
            .unwrap()
            .outcome,
        Outcome::Completed(_)
    ));
    assert_eq!(factory_calls.get(), 3);
    assert!(resumed.get());
}

#[test]
#[trace("TC-194", "FR-273-AC-7", "FR-273-AC-9", "FR-273-AC-11")]
fn deep_admitted_stack_uses_one_transition_and_returns_child_value() {
    std::thread::Builder::new().stack_size(64 * 1024).spawn(|| {
        let active = Rc::new(Cell::new(false)); let flag = Rc::clone(&active);
        let package = checked(vec![declaration("count", vec![("n".into(), ValueType::Integer)], ValueType::Integer,
            Body::new(512, move |mut args| {
                let Value::Integer(n) = args.remove(0) else { panic!("integer") };
                let n = n.to_u64().unwrap(); let flag = Rc::clone(&flag);
                move |_: &Frame<'_, '_>, completed: Option<Value>| {
                    assert!(!flag.replace(true));
                    let step = if let Some(Value::Integer(child)) = completed {
                        BodyStep::Return(Outcome::Completed(Value::Integer(Integer::from(child.to_u64().unwrap() + 1))))
                    } else if n == 0 {
                        BodyStep::Return(Outcome::Completed(Value::Integer(Integer::zero())))
                    } else {
                        BodyStep::Call { function: "count".into(), arguments: vec![Value::Integer(Integer::from(n - 1))] }
                    };
                    flag.set(false); step
                }
            }))]);
        let limits = bounds(); let owner = storage();
        for depth in [1_u64, 128, 4096] {
            let result = package.call("count", vec![Value::Integer(Integer::from(depth))], &ObjectClosure::default(), &limits, &owner).unwrap();
            assert!(matches!(result.outcome, Outcome::Completed(Value::Integer(value)) if value.to_u64() == Some(depth)));
            assert_eq!(owner.live(), 0); assert!(!active.get());
        }
    }).unwrap().join().unwrap();
}

#[test]
#[trace("TC-194", "FR-273-AC-10", "FR-010-AC-6")]
fn nested_arguments_run_in_order_and_cancelled_left_stops_later_calls() {
    for cancel_left in [false, true] {
        let visited = Rc::new(RefCell::new(Vec::new()));
        let left = Rc::clone(&visited);
        let right = Rc::clone(&visited);
        let enclosing = Rc::clone(&visited);
        let package = checked(vec![
            declaration(
                "left",
                vec![],
                ValueType::Boolean,
                one_step(move |frame, _| {
                    left.borrow_mut().push("left");
                    if cancel_left {
                        frame.bounds().cancel().cancel(CancelCause::Requested);
                    }
                    Outcome::Completed(Value::Boolean(true))
                }),
            ),
            declaration(
                "right",
                vec![],
                ValueType::Boolean,
                one_step(move |_, _| {
                    right.borrow_mut().push("right");
                    Outcome::Completed(Value::Boolean(false))
                }),
            ),
            declaration(
                "combine",
                vec![
                    ("a".into(), ValueType::Boolean),
                    ("b".into(), ValueType::Boolean),
                ],
                ValueType::Boolean,
                one_step(move |_, args| {
                    enclosing.borrow_mut().push("combine");
                    assert!(matches!(
                        args.as_slice(),
                        [Value::Boolean(true), Value::Boolean(false)]
                    ));
                    Outcome::Completed(Value::Boolean(true))
                }),
            ),
        ]);
        let owner = storage();
        let limits = bounds();
        let root = Body::new(256, |_| {
            let mut phase = 0;
            let mut first = None;
            move |_: &Frame<'_, '_>, completed: Option<Value>| {
                let step = match phase {
                    0 => BodyStep::Call {
                        function: "left".into(),
                        arguments: vec![],
                    },
                    1 => {
                        first = completed;
                        BodyStep::Call {
                            function: "right".into(),
                            arguments: vec![],
                        }
                    }
                    2 => BodyStep::Call {
                        function: "combine".into(),
                        arguments: vec![first.take().unwrap(), completed.unwrap()],
                    },
                    _ => BodyStep::Return(Outcome::Completed(completed.unwrap())),
                };
                phase += 1;
                step
            }
        });
        let expression = package
            .check_expression(vec![], ValueType::Boolean, root, &limits, &owner)
            .unwrap();
        let result = package
            .evaluate(
                &expression,
                vec![],
                &ObjectClosure::default(),
                &limits,
                &owner,
            )
            .unwrap();
        if cancel_left {
            assert!(matches!(
                result.outcome,
                Outcome::Stopped(Stop::Cancelled {
                    cause: CancelCause::Requested
                })
            ));
            assert_eq!(*visited.borrow(), ["left"]);
        } else {
            assert!(matches!(
                result.outcome,
                Outcome::Completed(Value::Boolean(true))
            ));
            assert_eq!(*visited.borrow(), ["left", "right", "combine"]);
        }
        assert_eq!(owner.live(), 0);
    }
}

#[test]
#[trace("TC-194", "FR-273-AC-8", "FR-278-AC-1")]
fn direct_package_reentry_preserves_invariant() {
    let holder: Rc<RefCell<Option<Rc<CheckedPackage>>>> = Rc::new(RefCell::new(None));
    let weak = Rc::downgrade(&holder);
    let package = checked(vec![declaration(
        "reenter",
        vec![],
        ValueType::Boolean,
        one_step(move |frame, _| {
            let holder = weak.upgrade().unwrap();
            let package = holder.borrow().as_ref().unwrap().clone();
            package
                .call(
                    "reenter",
                    vec![],
                    frame.objects(),
                    frame.bounds(),
                    frame.storage(),
                )
                .unwrap()
                .outcome
        }),
    )]);
    let package = Rc::new(package);
    *holder.borrow_mut() = Some(Rc::clone(&package));
    let owner = storage();
    assert!(
        matches!(package.call("reenter", vec![], &ObjectClosure::default(), &bounds(), &owner).unwrap().outcome,
        Outcome::Stopped(stop) if stop == stopped(CheckedInvariantCause::PackageReentry))
    );
    assert_eq!(owner.live(), 0);
}

#[trace("TC-195", "FR-273-AC-4")]
#[test]
fn tc_195_undischargeable_function_capability_negotiates_unsupported() {
    let requirement = IeeeItemRequirement {
        width: IeeeWidth::Binary64,
        operation: IeeeOperationKind::Add,
        rounding: RoundingMode::NearestEven,
        requires_finite_proof: false,
    };
    let backend = IeeeBackendCapabilities::default();
    let package = PackageDeclarations {
        types: Default::default(),
        functions: vec![FunctionDeclaration {
            name: "f".to_string(),
            parameters: Vec::new(),
            result: ValueType::Boolean,
            ieee_requirements: vec![requirement],
            integer_division_consumers: Vec::new(),
            measure_discharged: true,
            body: one_step(|_frame, _arguments| Outcome::Completed(Value::Boolean(true))),
        }],
    }
    .check(
        CheckMode::Linked,
        CheckingLimits::default(),
        &bounds(),
        &storage(),
    )
    .unwrap();
    let dispositions = negotiate_ieee(package.ieee_requirements("f").unwrap(), &backend);
    assert_eq!(dispositions.len(), 1);
    match dispositions[0] {
        IeeeDisposition::Unsupported(cause) => {
            assert_eq!(cause, IeeeUnsupportedCause::Width(IeeeWidth::Binary64))
        }
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

#[trace("TC-195", "FR-273-AC-4")]
#[test]
fn tc_195_dischargeable_requirements_negotiate_supported_or_requires_bound() {
    let mut backend = IeeeBackendCapabilities::default();
    backend.widths.insert(IeeeWidth::Binary64);
    backend.operations.insert(IeeeOperationKind::Add);
    backend.roundings.insert(RoundingMode::NearestEven);
    backend.exceptional_policy = true;
    backend.finite_proof = false;

    let plain = IeeeItemRequirement {
        width: IeeeWidth::Binary64,
        operation: IeeeOperationKind::Add,
        rounding: RoundingMode::NearestEven,
        requires_finite_proof: false,
    };
    let bounded = IeeeItemRequirement {
        requires_finite_proof: true,
        ..plain
    };
    let dispositions = negotiate_ieee(&[plain, bounded], &backend);
    assert_eq!(
        dispositions,
        vec![IeeeDisposition::Supported, IeeeDisposition::RequiresBound]
    );

    let mathematical = IntegerDivisionConsumer::Mathematical;
    assert_eq!(
        negotiate_integer_division(&[mathematical]),
        vec![IntegerDivisionDisposition::Supported]
    );
}

#[trace("TC-195", "FR-273-AC-4")]
#[test]
fn tc_195_negotiate_ieee_is_independent_of_execution_bounds() {
    let backend = IeeeBackendCapabilities::default();
    let requirement = IeeeItemRequirement {
        width: IeeeWidth::Binary64,
        operation: IeeeOperationKind::Add,
        rounding: RoundingMode::NearestEven,
        requires_finite_proof: false,
    };
    let dispositions = negotiate_ieee(&[requirement], &backend);
    assert_eq!(dispositions.len(), 1);
}

// TC-195, FR-273-AC-4: `IeeeDisposition` has no conversion to `Outcome<Value>`
// or `InputRefusal`. That is a static property, not a runtime one, so it is
// enforced by a real `compile_fail` doctest on `IeeeDisposition` itself
// (`src/scalar/ieee.rs`, run under `cargo test --doc`) rather than by a
// `#[test]` here — a doc comment on a `#[test]` fn in an integration test
// file is never scanned as a doctest, so that placement would have been
// silently vacuous.

#[trace("TC-195", "FR-273-AC-4")]
#[test]
fn tc_195_supported_function_applies_normally_and_produces_no_disposition() {
    let mut backend = IeeeBackendCapabilities::default();
    backend.widths.insert(IeeeWidth::Binary64);
    backend.operations.insert(IeeeOperationKind::Add);
    backend.roundings.insert(RoundingMode::NearestEven);
    backend.exceptional_policy = true;

    let requirement = IeeeItemRequirement {
        width: IeeeWidth::Binary64,
        operation: IeeeOperationKind::Add,
        rounding: RoundingMode::NearestEven,
        requires_finite_proof: false,
    };
    let package = PackageDeclarations {
        types: Default::default(),
        functions: vec![FunctionDeclaration {
            name: "f".to_string(),
            parameters: Vec::new(),
            result: ValueType::Boolean,
            ieee_requirements: vec![requirement],
            integer_division_consumers: Vec::new(),
            measure_discharged: true,
            body: one_step(|_frame, _arguments| Outcome::Completed(Value::Boolean(true))),
        }],
    }
    .check(
        CheckMode::Linked,
        CheckingLimits::default(),
        &bounds(),
        &storage(),
    )
    .unwrap();

    assert_eq!(
        negotiate_ieee(package.ieee_requirements("f").unwrap(), &backend),
        vec![IeeeDisposition::Supported]
    );

    let objects = ObjectClosure::default();
    let evaluation = package
        .call("f", Vec::new(), &objects, &bounds(), &storage())
        .unwrap();
    assert!(matches!(
        evaluation.outcome,
        Outcome::Completed(Value::Boolean(true))
    ));
}

// ---- PackageDeclarations::check: what a generated package must supply -----

#[trace("TC-194", "FR-273-AC-1")]
#[test]
fn tc_194_ambiguous_function_names_refuse_admission() {
    let package = PackageDeclarations {
        types: Default::default(),
        functions: vec![
            FunctionDeclaration {
                name: "dup".to_string(),
                parameters: Vec::new(),
                result: ValueType::Boolean,
                ieee_requirements: Vec::new(),
                integer_division_consumers: Vec::new(),
                measure_discharged: true,
                body: one_step(|_frame, _arguments| Outcome::Completed(Value::Boolean(true))),
            },
            FunctionDeclaration {
                name: "dup".to_string(),
                parameters: Vec::new(),
                result: ValueType::Boolean,
                ieee_requirements: Vec::new(),
                integer_division_consumers: Vec::new(),
                measure_discharged: true,
                body: one_step(|_frame, _arguments| Outcome::Completed(Value::Boolean(false))),
            },
        ],
    };
    let refusals = expect_check_refusals(package.check(
        CheckMode::Linked,
        CheckingLimits::default(),
        &bounds(),
        &storage(),
    ));
    assert_eq!(refusals.len(), 2);
    let expected_loci = vec![
        Location {
            origin: Origin::Body {
                function: "dup".to_string(),
                index: 0,
            },
            path: Vec::new(),
        },
        Location {
            origin: Origin::Body {
                function: "dup".to_string(),
                index: 1,
            },
            path: Vec::new(),
        },
    ];
    for refusal in &refusals {
        match &refusal.cause {
            CheckCause::AmbiguousName { name, loci } => {
                assert_eq!(name, "dup");
                assert_eq!(loci, &expected_loci);
            }
            other => panic!("expected CheckCause::AmbiguousName, got {other:?}"),
        }
    }
}

#[trace("TC-194", "FR-273-AC-1")]
#[test]
fn tc_194_undischarged_measure_refuses_admission() {
    let package = PackageDeclarations {
        types: Default::default(),
        functions: vec![FunctionDeclaration {
            name: "f".to_string(),
            parameters: Vec::new(),
            result: ValueType::Boolean,
            ieee_requirements: Vec::new(),
            integer_division_consumers: Vec::new(),
            measure_discharged: false,
            body: one_step(|_frame, _arguments| Outcome::Completed(Value::Boolean(true))),
        }],
    };
    let refusals = expect_check_refusals(package.check(
        CheckMode::Linked,
        CheckingLimits::default(),
        &bounds(),
        &storage(),
    ));
    assert_eq!(refusals.len(), 1);
    assert_eq!(refusals[0].cause, CheckCause::UndischargedMeasure);
}
