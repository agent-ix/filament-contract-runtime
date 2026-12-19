// SPDX-License-Identifier: AGPL-3.0-or-later
//! Declaration-ordered operand addresses over the single retained program.

use alloc::vec::Vec;
use filament_exact::{
    Bounds, CollectionKind, MemberOwner, NodeRankTable, Presence, Stop, StorageBudget,
    StorageLease, ValueType,
};
use filament_semantic_value::declaration::CompositeShape;

use super::program::{
    preparation_capacity, preparation_lease, preparation_order, preparation_rank,
    preparation_search, preparation_sort, preparation_vec,
};
use super::{
    ExpressionId, Operation, Program, ProgramParts, ProgramRefusal, ProgramRefusalCode as Code,
};

pub(super) struct Construction {
    records: Vec<Option<Vec<ExpressionId>>>,
}

fn refusal(parts: &ProgramParts, index: usize, code: Code) -> ProgramRefusal {
    ProgramRefusal {
        code,
        node: parts.expressions.get(index).map(|node| node.key.clone()),
        membership_failure: None,
        storage_failure: None,
    }
}

impl Construction {
    pub(super) fn prepare(
        parts: &ProgramParts,
        bounds: &Bounds,
        storage: &StorageBudget,
        retained: &mut StorageLease,
    ) -> Result<Self, ProgramRefusal> {
        let mut records = preparation_vec(parts.expressions.len(), retained, None)?;
        records.resize_with(parts.expressions.len(), || None);
        for (index, node) in parts.expressions.iter().enumerate() {
            bounds
                .poll()
                .map_err(|stop| ProgramRefusal::stopped(stop, Some(&node.key)))?;
            if !matches!(
                node.operation,
                Operation::Record { .. }
                    | Operation::Tuple { .. }
                    | Operation::Union { .. }
                    | Operation::Sequence { .. }
            ) {
                continue;
            }
            if matches!(node.operation, Operation::Sequence { .. }) {
                if !matches!(&node.value_type, ValueType::Collection(value) if value.kind() == CollectionKind::Sequence)
                {
                    return Err(refusal(parts, index, Code::TypeMismatch));
                }
                continue;
            }
            let ValueType::Composite(key) = &node.value_type else {
                return Err(refusal(parts, index, Code::TypeMismatch));
            };
            let declaration = parts
                .types
                .composite(key, bounds, storage)
                .map_err(|stop| ProgramRefusal::stopped(stop, Some(&node.key)))?
                .ok_or_else(|| refusal(parts, index, Code::TypeMismatch))?;
            match (&node.operation, declaration.shape()) {
                (Operation::Union { variant, positions }, CompositeShape::Union(_)) => {
                    let (_, member) = parts
                        .types
                        .union_member(key, variant, bounds)
                        .map_err(|stop| ProgramRefusal::stopped(stop, Some(&node.key)))?
                        .filter(|(_, member)| member.member().is_some())
                        .ok_or_else(|| refusal(parts, index, Code::InvalidReference))?;
                    if positions.len() != member.positions().len() {
                        return Err(refusal(parts, index, Code::TypeMismatch));
                    }
                }
                (Operation::Tuple { positions }, CompositeShape::Tuple(types)) => {
                    if positions.len() != types.len() {
                        return Err(refusal(parts, index, Code::TypeMismatch));
                    }
                }
                (Operation::Record { fields }, CompositeShape::Record(declared)) => {
                    if fields.len() != declared.len() {
                        return Err(refusal(parts, index, Code::TypeMismatch));
                    }
                    let mut scratch = preparation_lease(storage, Some(&node.key))?;
                    let mut ordered = preparation_vec(fields.len(), &mut scratch, Some(&node.key))?;
                    for (member, child) in fields {
                        bounds
                            .poll()
                            .map_err(|stop| ProgramRefusal::stopped(stop, Some(&node.key)))?;
                        let MemberOwner::Node(owner) = member.owner() else {
                            return Err(refusal(parts, index, Code::InvalidReference));
                        };
                        ordered.push((owner, member.member(), *child));
                    }
                    let count = ordered
                        .len()
                        .checked_add(1)
                        .ok_or_else(|| preparation_capacity(Some(&node.key)))?;
                    let ranks = NodeRankTable::build_bounded(
                        core::iter::once(key).chain(ordered.iter().map(|(owner, _, _)| *owner)),
                        count,
                        bounds,
                        storage,
                    )
                    .map_err(|stop| ProgramRefusal::stopped(stop, Some(&node.key)))?;
                    let expected_rank = preparation_rank(&ranks, key, bounds)?;
                    for (owner, _, _) in &ordered {
                        if preparation_rank(&ranks, owner, bounds)? != expected_rank {
                            return Err(refusal(parts, index, Code::InvalidReference));
                        }
                    }
                    drop(ranks);
                    preparation_sort(&mut ordered, |left, right| {
                        preparation_order(
                            left.1.as_bytes(),
                            right.1.as_bytes(),
                            bounds,
                            Some(&node.key),
                        )
                    })?;
                    for pair in ordered.windows(2) {
                        if let [left, right] = pair {
                            if preparation_order(
                                left.1.as_bytes(),
                                right.1.as_bytes(),
                                bounds,
                                Some(&node.key),
                            )?
                            .is_eq()
                            {
                                return Err(refusal(parts, index, Code::InvalidReference));
                            }
                        }
                    }
                    let mut operands = preparation_vec(declared.len(), retained, Some(&node.key))?;
                    for field in declared {
                        bounds
                            .poll()
                            .map_err(|stop| ProgramRefusal::stopped(stop, Some(&node.key)))?;
                        if field.presence() != Presence::Required {
                            return Err(refusal(parts, index, Code::TypeMismatch));
                        }
                        let position = preparation_search(&ordered, |entry| {
                            preparation_order(
                                entry.1.as_bytes(),
                                field.name().as_bytes(),
                                bounds,
                                Some(&node.key),
                            )
                        })?
                        .ok_or_else(|| refusal(parts, index, Code::InvalidReference))?;
                        let (_, _, child) = ordered
                            .get(position)
                            .ok_or_else(|| refusal(parts, index, Code::InvalidReference))?;
                        operands.push(*child);
                    }
                    let target = records
                        .get_mut(index)
                        .ok_or_else(|| refusal(parts, index, Code::InvalidReference))?;
                    *target = Some(operands);
                }
                _ => return Err(refusal(parts, index, Code::TypeMismatch)),
            }
        }
        Ok(Self { records })
    }
}

pub(super) fn operands(program: &Program, expression: ExpressionId) -> Option<&[ExpressionId]> {
    match &program.expression(expression)?.operation {
        Operation::Record { .. } => program.construction.records.get(expression.0)?.as_deref(),
        Operation::Tuple { positions }
        | Operation::Union { positions, .. }
        | Operation::Sequence {
            elements: positions,
        } => Some(positions),
        _ => None,
    }
}

pub(super) fn expected<'a>(
    program: &'a Program,
    expression: ExpressionId,
    position: usize,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<Option<&'a ValueType>, Stop> {
    let Some(node) = program.expression(expression) else {
        return Ok(None);
    };
    if let Operation::Sequence { elements } = &node.operation {
        if elements.get(position).is_none() {
            return Ok(None);
        }
        let ValueType::Collection(value) = &node.value_type else {
            return Ok(None);
        };
        return Ok(Some(value.element()));
    }
    let ValueType::Composite(key) = &node.value_type else {
        return Ok(None);
    };
    if let Operation::Union { variant, .. } = &node.operation {
        return Ok(program
            .types()
            .union_member(key, variant, bounds)?
            .and_then(|(_, member)| member.positions().get(position)));
    }
    let Some(declaration) = program.types().composite(key, bounds, storage)? else {
        return Ok(None);
    };
    Ok(match declaration.shape() {
        CompositeShape::Record(fields) => fields.get(position).map(|field| field.value_type()),
        CompositeShape::Tuple(positions) => positions.get(position),
        CompositeShape::Union(_) => None,
    })
}
