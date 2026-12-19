// SPDX-License-Identifier: AGPL-3.0-or-later
//! Scoped order-preserving map and filter over canonical sequence owners.

use super::{
    broken, resolve, ActiveBinding, Broken, ExpressionId, Failure, Frame, Machine, Operand,
    Operation, Program, Projection, Resources, Scope, ScratchLease, Site, StepResourceStop, Value,
    ValueType,
};
use alloc::vec::Vec;
use filament_exact::{CollectionKind, CollectionValue, ValueArc};
use ix_trace_rs::implements;

pub(super) struct MapState {
    expression: ExpressionId,
    scope: Scope,
    source: ValueArc<CollectionValue>,
    next: usize,
    /// Reserved once for at most one value per source occurrence.
    results: Vec<Value>,
    lease: ScratchLease,
    base: usize,
    previous_item: Option<ActiveBinding>,
    bound: bool,
}

impl MapState {
    pub(super) fn expression(&self) -> ExpressionId {
        self.expression
    }
}

impl Machine {
    #[implements("interface-010-AC-4", "interface-010-AC-3")]
    pub(super) fn map_start(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        scope: Scope,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let source = self
            .values
            .pop()
            .ok_or_else(|| broken(site, Broken::ValueStack))?;
        let source = resolve(
            program,
            supplied,
            &self.projections,
            &self.computed,
            source,
            site,
        )?;
        let Value::Collection(source) = source else {
            return Err(broken(site, Broken::Projection));
        };
        if source.collection_type().kind() != CollectionKind::Sequence {
            return Err(broken(site, Broken::Projection));
        }
        let source = ValueArc::clone(source);
        // The suspended operation retains one source owner and one result owner.
        for _ in 0..2 {
            self.slot(resources, site)?;
            self.active_folds = self
                .active_folds
                .checked_add(1)
                .ok_or_else(|| StepResourceStop::storage(1, Some(site.into())))?;
        }
        resources
            .check_occurrences(filament_exact::length_amount(source.elements().len()), site)?;
        let (results, lease) = self.value_storage(source.elements().len(), resources, site)?;
        self.frame(
            Frame::MapNext(MapState {
                expression,
                scope,
                source,
                next: 0,
                results,
                lease,
                base: self.values.len(),
                previous_item: None,
                bound: false,
            }),
            resources,
        )
    }

    #[implements("interface-010-AC-4", "interface-010-AC-3")]
    pub(super) fn map_next(
        &mut self,
        program: &Program,
        mut state: MapState,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(state.expression);
        let node = program
            .expression(state.expression)
            .ok_or_else(|| broken(site, Broken::Address))?;
        let (item, scoped) = match &node.operation {
            Operation::SequenceMap { item, body, .. } => (*item, *body),
            Operation::SequenceFilter {
                item, predicate, ..
            } => (*item, *predicate),
            _ => return Err(broken(site, Broken::Address)),
        };
        if item.function != state.scope.function {
            return Err(broken(site, Broken::Binding));
        }
        let (item_slot, _) = program
            .bindings
            .resolve(item)
            .ok_or_else(|| broken(site, Broken::Binding))?;
        if state.source.elements().get(state.next).is_none() {
            let ValueType::Collection(result_type) = &node.value_type else {
                return Err(broken(site, Broken::Address));
            };
            if state.bound {
                self.restore(
                    state.expression,
                    item_slot,
                    state.previous_item,
                    state.scope.invocation,
                )?;
            }
            self.active_folds = self
                .active_folds
                .checked_sub(2)
                .ok_or_else(|| broken(site, Broken::ValueStack))?;
            drop(state.lease);
            let outcome = filament_exact::form(
                result_type,
                state.results,
                &resources.bounds,
                &resources.storage,
            );
            return self.computed_result(outcome, site, resources);
        }
        resources.poll(site)?;
        self.slot(resources, site)?;
        let projection = self.projections.len();
        self.projections.push(Projection::Sequence {
            owner: ValueArc::clone(&state.source),
            position: state.next,
        });
        let operand = Operand::Projection(projection);
        if state.bound {
            let target = self
                .bindings
                .get_mut(item_slot)
                .ok_or_else(|| broken(site, Broken::Address))?;
            if target
                .as_ref()
                .is_none_or(|binding| binding.invocation != state.scope.invocation)
            {
                return Err(broken(site, Broken::Binding));
            }
            *target = Some(ActiveBinding {
                invocation: state.scope.invocation,
                operand,
            });
        } else {
            self.slot(resources, site)?;
            state.previous_item =
                self.activate(item_slot, operand, state.scope.invocation, site)?;
            state.bound = true;
        }
        state.next = state
            .next
            .checked_add(1)
            .ok_or_else(|| StepResourceStop::storage(1, Some(site.into())))?;
        let scope = state.scope;
        self.frame(Frame::MapBody(state), resources)?;
        self.frame(
            Frame::Evaluate {
                expression: scoped,
                scope,
            },
            resources,
        )
    }

    pub(super) fn map_body(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        mut state: MapState,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(state.expression);
        let operand = self
            .values
            .pop()
            .ok_or_else(|| broken(site, Broken::ValueStack))?;
        if self.values.len() != state.base {
            return Err(broken(site, Broken::ValueStack));
        }
        let node = program
            .expression(state.expression)
            .ok_or_else(|| broken(site, Broken::Address))?;
        if matches!(node.operation, Operation::SequenceMap { .. }) {
            let equal = self
                .checks
                .expressions
                .get(state.expression.0)
                .and_then(|edges| edges.first())
                .copied()
                .ok_or_else(|| broken(site, Broken::Address))?;
            if !equal {
                let ValueType::Collection(result) = &node.value_type else {
                    return Err(broken(site, Broken::Address));
                };
                self.admit(
                    program,
                    supplied,
                    operand,
                    result.element(),
                    site,
                    resources,
                )?;
            }
            let value = resources.copy_value(
                resolve(
                    program,
                    supplied,
                    &self.projections,
                    &self.computed,
                    operand,
                    site,
                )?,
                site,
            )?;
            state.results.push(value);
        } else {
            let Value::Boolean(keep) = resolve(
                program,
                supplied,
                &self.projections,
                &self.computed,
                operand,
                site,
            )?
            else {
                return Err(broken(site, Broken::Condition));
            };
            if *keep {
                let position = state
                    .next
                    .checked_sub(1)
                    .ok_or_else(|| broken(site, Broken::Address))?;
                let value = resources.copy_value(
                    state
                        .source
                        .elements()
                        .get(position)
                        .ok_or_else(|| broken(site, Broken::Address))?,
                    site,
                )?;
                state.results.push(value);
            }
        }
        self.frame(Frame::MapNext(state), resources)
    }
}
