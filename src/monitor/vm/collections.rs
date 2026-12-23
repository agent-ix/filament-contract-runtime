// SPDX-License-Identifier: AGPL-3.0-or-later
//! Native canonical payload formation and sequence-only occurrence traversal.

use super::{
    broken, resolve, scalar_stop, Broken, ExpressionId, Failure, Frame, Integer, Machine,
    Operation, Outcome, Program, Resources, Scope, ScratchLease, Site, StepResourceStop,
    UnionValue, Value, ValueType,
};
use alloc::vec::Vec;
use filament_exact::{CollectionKind, LimitKind, Needed, Stop};
use ix_trace_rs::implements;

impl Machine {
    pub(super) fn sequence_element(
        &mut self,
        program: &Program,
        expression: ExpressionId,
        position: usize,
        scope: Scope,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let child = super::super::construction::operands(program, expression)
            .and_then(|values| values.get(position))
            .copied()
            .ok_or_else(|| broken(site, Broken::Address))?;
        resources.poll(site)?;
        self.frame(
            Frame::ConstructCheck {
                expression,
                position,
            },
            resources,
        )?;
        self.frame(
            Frame::Evaluate {
                expression: child,
                scope,
            },
            resources,
        )
    }

    pub(super) fn value_storage(
        &self,
        count: usize,
        resources: &Resources,
        site: Site,
    ) -> Result<(Vec<Value>, ScratchLease), Failure> {
        let live = self
            .values
            .len()
            .checked_add(self.arguments.len())
            .and_then(|n| n.checked_add(self.active_bindings))
            .and_then(|n| n.checked_add(self.active_folds))
            .and_then(|n| n.checked_add(self.projections.len()))
            .and_then(|n| n.checked_add(self.computed.len()))
            .ok_or_else(|| StepResourceStop::storage(count, Some(site.into())))?;
        resources.reserve(live, count, site)
    }

    #[implements("interface-010-AC-1", "interface-010-AC-3", "interface-011-AC-3")]
    pub(super) fn construct_values(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        base: usize,
        count: usize,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        resources.check_occurrences(filament_exact::length_amount(count), site)?;
        let (mut values, lease) = self.value_storage(count, resources, site)?;
        for operand in self
            .values
            .get(base..)
            .ok_or_else(|| broken(site, Broken::ValueStack))?
        {
            resources.visit(site)?;
            values.push(resources.copy_value(
                resolve(
                    program,
                    supplied,
                    &self.projections,
                    &self.computed,
                    *operand,
                    site,
                )?,
                site,
            )?);
        }
        let node = program
            .expression(expression)
            .ok_or_else(|| broken(site, Broken::Address))?;
        // Native construction acquires the moved source buffer under the same owner.
        drop(lease);
        let outcome = match (&node.operation, &node.value_type) {
            (Operation::Sequence { .. }, ValueType::Collection(value_type)) => {
                filament_exact::form(value_type, values, &resources.bounds, &resources.storage)
            }
            (Operation::Union { variant, .. }, ValueType::Composite(key)) => {
                let binding = program
                    .types()
                    .union_member(key, variant, &resources.bounds)
                    .map_err(|stop| scalar_stop(site, stop))?
                    .and_then(|(_, member)| member.member())
                    .ok_or_else(|| broken(site, Broken::Projection))?;
                UnionValue::construct_admitted(
                    binding.clone(),
                    values,
                    &resources.bounds,
                    &resources.storage,
                )
            }
            _ => return Err(broken(site, Broken::Address)),
        };
        self.values.truncate(base);
        self.computed_result(outcome, site, resources)
    }

    #[implements("interface-010-AC-1", "interface-010-AC-3")]
    pub(super) fn sequence_query(
        &mut self,
        program: &Program,
        supplied: &[&Value],
        expression: ExpressionId,
        resources: &mut Resources,
    ) -> Result<(), Failure> {
        let site = Site::Expression(expression);
        let operand = self
            .values
            .pop()
            .ok_or_else(|| broken(site, Broken::ValueStack))?;
        let value = resolve(
            program,
            supplied,
            &self.projections,
            &self.computed,
            operand,
            site,
        )?;
        let Value::Collection(owner) = value else {
            return Err(broken(site, Broken::Projection));
        };
        if owner.collection_type().kind() != CollectionKind::Sequence {
            return Err(broken(site, Broken::Projection));
        }
        let node = program
            .expression(expression)
            .ok_or_else(|| broken(site, Broken::Address))?;
        if matches!(node.operation, Operation::SequenceSize { .. }) {
            let count = Integer::from(owner.elements().len());
            let needed = count.magnitude_bits();
            let bound = resources.bounds.limits().integer_bits;
            if needed > bound {
                return Err(super::scalar_stop(
                    site,
                    Stop::ValueLimit {
                        limit: LimitKind::IntegerBits,
                        bound,
                        needed: Needed::Exact(needed),
                    },
                ));
            }
            resources.check_occurrences(1, site)?;
            return self.computed_result(
                Outcome::Completed(Value::Integer(count)),
                site,
                resources,
            );
        }
        let ValueType::Collection(result_type) = &node.value_type else {
            return Err(broken(site, Broken::Projection));
        };
        let mut count = 0_usize;
        for value in owner.elements() {
            resources.visit(site)?;
            let Value::Collection(inner) = value else {
                return Err(broken(site, Broken::Projection));
            };
            if inner.collection_type().kind() != CollectionKind::Sequence {
                return Err(broken(site, Broken::Projection));
            }
            count = count
                .checked_add(inner.elements().len())
                .ok_or_else(|| StepResourceStop::storage(usize::MAX, Some(site.into())))?;
        }
        resources.check_occurrences(filament_exact::length_amount(count), site)?;
        let (mut values, lease) = self.value_storage(count, resources, site)?;
        for value in owner.elements() {
            resources.visit(site)?;
            let Value::Collection(inner) = value else {
                return Err(broken(site, Broken::Projection));
            };
            for value in inner.elements() {
                resources.visit(site)?;
                values.push(resources.copy_value(value, site)?);
            }
        }
        drop(lease);
        let outcome =
            filament_exact::form(result_type, values, &resources.bounds, &resources.storage);
        self.computed_result(outcome, site, resources)
    }
}
