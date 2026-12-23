// SPDX-License-Identifier: AGPL-3.0-or-later
//! Compact indexes over the one retained lexical expression arena.

use alloc::vec::Vec;

use filament_exact::{Bounds, StorageBudget, StorageLease, ValueType};

use super::program::{preparation_capacity, preparation_lease, preparation_vec};
use super::{ExpressionId, LocalId, Operation, ProgramParts, ProgramRefusal, ProgramRefusalCode};

#[derive(Clone, Copy)]
pub(super) enum TypeSource {
    Expression(ExpressionId),
    SequenceElement(ExpressionId),
}

impl TypeSource {
    pub(super) fn value_type(self, parts: &ProgramParts) -> Option<&ValueType> {
        match self {
            Self::Expression(id) => Some(&parts.expressions.get(id.0)?.value_type),
            Self::SequenceElement(id) => match &parts.expressions.get(id.0)?.value_type {
                ValueType::Collection(value) => Some(value.element()),
                _ => None,
            },
        }
    }
}

fn declarations(node: &Operation, id: ExpressionId) -> [Option<(LocalId, TypeSource)>; 2] {
    match node {
        Operation::Let { binding, value, .. } => {
            [Some((*binding, TypeSource::Expression(*value))), None]
        }
        Operation::SequenceFold {
            accumulator,
            item,
            sequence,
            ..
        } => [
            Some((*accumulator, TypeSource::Expression(id))),
            Some((*item, TypeSource::SequenceElement(*sequence))),
        ],
        Operation::SequenceMap { item, sequence, .. }
        | Operation::SequenceFilter { item, sequence, .. } => {
            [Some((*item, TypeSource::SequenceElement(*sequence))), None]
        }
        _ => [None, None],
    }
}

pub(super) struct Bindings {
    offsets: Vec<usize>,
    values: Vec<Option<TypeSource>>,
}

fn invalid(parts: &ProgramParts, expression: usize) -> ProgramRefusal {
    ProgramRefusal {
        code: ProgramRefusalCode::InvalidBinding,
        node: parts
            .expressions
            .get(expression)
            .map(|value| value.key.clone()),
        membership_failure: None,
        storage_failure: None,
    }
}

impl Bindings {
    pub(super) fn prepare(
        parts: &ProgramParts,
        bounds: &Bounds,
        storage: &StorageBudget,
        retained: &mut StorageLease,
    ) -> Result<Self, ProgramRefusal> {
        let mut scratch = preparation_lease(storage, None)?;
        let mut counts = preparation_vec(parts.functions.len(), &mut scratch, None)?;
        counts.resize(parts.functions.len(), 0_usize);
        for (index, node) in parts.expressions.iter().enumerate() {
            bounds
                .poll()
                .map_err(|stop| ProgramRefusal::stopped(stop, Some(&node.key)))?;
            for (binding, _) in declarations(&node.operation, ExpressionId(index))
                .into_iter()
                .flatten()
            {
                let count = counts
                    .get_mut(binding.function.0)
                    .ok_or_else(|| invalid(parts, index))?;
                *count = count
                    .checked_add(1)
                    .ok_or_else(|| preparation_capacity(Some(&node.key)))?;
            }
        }
        let mut offsets = preparation_vec(
            counts
                .len()
                .checked_add(1)
                .ok_or_else(|| preparation_capacity(None))?,
            retained,
            None,
        )?;
        offsets.push(0_usize);
        let mut total = 0_usize;
        for count in counts {
            bounds
                .poll()
                .map_err(|stop| ProgramRefusal::stopped(stop, None))?;
            total = total
                .checked_add(count)
                .ok_or_else(|| preparation_capacity(None))?;
            offsets.push(total);
        }
        drop(scratch);
        let mut values = preparation_vec(total, retained, None)?;
        values.resize(total, None);
        let mut result = Self { offsets, values };
        for (index, node) in parts.expressions.iter().enumerate() {
            bounds
                .poll()
                .map_err(|stop| ProgramRefusal::stopped(stop, Some(&node.key)))?;
            for (binding, value) in declarations(&node.operation, ExpressionId(index))
                .into_iter()
                .flatten()
            {
                let slot = result.slot(binding).ok_or_else(|| invalid(parts, index))?;
                let entry = result
                    .values
                    .get_mut(slot)
                    .ok_or_else(|| invalid(parts, index))?;
                if entry.replace(value).is_some() {
                    return Err(invalid(parts, index));
                }
            }
        }
        for (index, node) in parts.expressions.iter().enumerate() {
            bounds
                .poll()
                .map_err(|stop| ProgramRefusal::stopped(stop, Some(&node.key)))?;
            if let Operation::Local(binding) = node.operation {
                if result.resolve(binding).is_none() {
                    return Err(invalid(parts, index));
                }
            }
        }
        Ok(result)
    }

    fn slot(&self, binding: LocalId) -> Option<usize> {
        let start = *self.offsets.get(binding.function.0)?;
        let end = *self.offsets.get(binding.function.0.checked_add(1)?)?;
        let at = start.checked_add(binding.position)?;
        (at < end).then_some(at)
    }

    pub(super) fn resolve(&self, binding: LocalId) -> Option<(usize, TypeSource)> {
        let slot = self.slot(binding)?;
        Some((slot, self.values.get(slot).copied().flatten()?))
    }

    pub(super) fn len(&self) -> usize {
        self.values.len()
    }
}
