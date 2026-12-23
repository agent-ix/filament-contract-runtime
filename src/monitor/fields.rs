// SPDX-License-Identifier: AGPL-3.0-or-later
//! Resolve only requested record declarations, retaining private slot addresses.

use alloc::vec::Vec;
use filament_exact::{Bounds, MemberOwner, NodeRankTable, Presence, StorageBudget, StorageLease};
use filament_semantic_value::declaration::CompositeShape;

use super::program::{
    preparation_lease, preparation_order, preparation_rank, preparation_search, preparation_sort,
    preparation_vec,
};
use super::{ExpressionId, Operation, ProgramParts, ProgramRefusal, ProgramRefusalCode as Code};

pub(super) struct Fields {
    positions: Vec<Option<usize>>,
}

fn refusal(parts: &ProgramParts, index: usize, code: Code) -> ProgramRefusal {
    ProgramRefusal {
        code,
        node: parts.expressions.get(index).map(|node| node.key.clone()),
        membership_failure: None,
        storage_failure: None,
    }
}

impl Fields {
    pub(super) fn prepare(
        parts: &ProgramParts,
        bounds: &Bounds,
        storage: &StorageBudget,
        retained: &mut StorageLease,
    ) -> Result<Self, ProgramRefusal> {
        let mut positions = preparation_vec(parts.expressions.len(), retained, None)?;
        positions.resize(parts.expressions.len(), None);
        let mut scratch = preparation_lease(storage, None)?;
        let mut requests = preparation_vec(parts.expressions.len(), &mut scratch, None)?;
        for (index, node) in parts.expressions.iter().enumerate() {
            bounds
                .poll()
                .map_err(|stop| ProgramRefusal::stopped(stop, Some(&node.key)))?;
            if let Operation::RecordField { member, .. } = &node.operation {
                let MemberOwner::Node(owner) = member.owner() else {
                    return Err(refusal(parts, index, Code::InvalidReference));
                };
                requests.push((0_usize, owner, member.member(), index));
            }
        }
        let ranks = NodeRankTable::build_bounded(
            requests.iter().map(|request| request.1),
            requests.len(),
            bounds,
            storage,
        )
        .map_err(|stop| ProgramRefusal::stopped(stop, None))?;
        for request in &mut requests {
            request.0 = preparation_rank(&ranks, request.1, bounds)?;
        }
        drop(ranks);
        preparation_sort(&mut requests, |left, right| {
            bounds.poll().map_err(|stop| {
                ProgramRefusal::stopped(stop, parts.expressions.get(left.3).map(|node| &node.key))
            })?;
            let rank = left.0.cmp(&right.0);
            if !rank.is_eq() {
                return Ok(rank);
            }
            preparation_order(
                left.2.as_bytes(),
                right.2.as_bytes(),
                bounds,
                parts.expressions.get(left.3).map(|node| &node.key),
            )
        })?;
        let mut remaining = requests.as_slice();
        while let Some((rank, owner, _, index)) = remaining.first() {
            let mut end = 0_usize;
            for (candidate, _, _, index) in remaining {
                bounds.poll().map_err(|stop| {
                    ProgramRefusal::stopped(
                        stop,
                        parts.expressions.get(*index).map(|node| &node.key),
                    )
                })?;
                if candidate != rank {
                    break;
                }
                end = end
                    .checked_add(1)
                    .ok_or_else(|| super::program::preparation_capacity(None))?;
            }
            let (group, rest) = remaining
                .split_at_checked(end)
                .ok_or_else(|| super::program::preparation_capacity(None))?;
            let declaration = parts
                .types
                .composite(owner, bounds, storage)
                .map_err(|stop| {
                    ProgramRefusal::stopped(
                        stop,
                        parts.expressions.get(*index).map(|node| &node.key),
                    )
                })?
                .ok_or_else(|| refusal(parts, *index, Code::TypeMismatch))?;
            let CompositeShape::Record(fields) = declaration.shape() else {
                return Err(refusal(parts, *index, Code::TypeMismatch));
            };
            let source = parts.expressions.get(*index).map(|node| &node.key);
            let mut group_scratch = preparation_lease(storage, source)?;
            let mut ordered = preparation_vec(fields.len(), &mut group_scratch, source)?;
            ordered.extend(fields.iter().enumerate());
            preparation_sort(&mut ordered, |left, right| {
                preparation_order(
                    left.1.name().as_bytes(),
                    right.1.name().as_bytes(),
                    bounds,
                    source,
                )
            })?;
            for (_, _, member, index) in group {
                bounds.poll().map_err(|stop| {
                    ProgramRefusal::stopped(
                        stop,
                        parts.expressions.get(*index).map(|node| &node.key),
                    )
                })?;
                let found = preparation_search(&ordered, |(_, field)| {
                    preparation_order(
                        field.name().as_bytes(),
                        member.as_bytes(),
                        bounds,
                        parts.expressions.get(*index).map(|node| &node.key),
                    )
                })?
                .ok_or_else(|| refusal(parts, *index, Code::InvalidReference))?;
                let (position, field) = ordered
                    .get(found)
                    .ok_or_else(|| refusal(parts, *index, Code::InvalidReference))?;
                let node = parts
                    .expressions
                    .get(*index)
                    .ok_or_else(|| refusal(parts, *index, Code::InvalidReference))?;
                if field.presence() != Presence::Required
                    || !parts
                        .types
                        .same_type(field.value_type(), &node.value_type, bounds)
                        .map_err(|stop| ProgramRefusal::stopped(stop, Some(&node.key)))?
                {
                    return Err(refusal(parts, *index, Code::TypeMismatch));
                }
                let slot = positions
                    .get_mut(*index)
                    .ok_or_else(|| refusal(parts, *index, Code::InvalidReference))?;
                *slot = Some(*position);
            }
            remaining = rest;
        }
        Ok(Self { positions })
    }

    pub(super) fn position(&self, expression: ExpressionId) -> Option<usize> {
        self.positions.get(expression.0).copied().flatten()
    }
}
