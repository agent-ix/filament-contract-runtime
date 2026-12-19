// SPDX-License-Identifier: AGPL-3.0-or-later
//! Executable integrity checks; source-language admission remains upstream.

use alloc::vec::Vec;

use filament_exact::{
    Bounds, CollectionKind, Integer, MemberOwner, NodeKey, NodeRankTable, Presence, StorageBudget,
    StorageLease, ValueType,
};
use filament_semantic_value::{
    declaration::{CompositeShape, TypeCheckError},
    quantity::QuantityUnit,
};

use super::program::{
    preparation_capacity, preparation_lease, preparation_order, preparation_rank, preparation_sort,
    preparation_vec, reserve_preparation, Expression, ExpressionId, FunctionId, Operation,
    ProgramParts, ProgramRefusal, ProgramRefusalCode as Code,
};

fn refusal(code: Code, node: Option<&NodeKey>) -> ProgramRefusal {
    ProgramRefusal {
        code,
        node: node.cloned(),
        membership_failure: None,
        storage_failure: None,
    }
}

fn type_refusal(error: TypeCheckError, node: Option<&NodeKey>) -> ProgramRefusal {
    match error {
        TypeCheckError::Refused(_) => refusal(Code::TypeMismatch, node),
        TypeCheckError::Stopped(stop) => ProgramRefusal::stopped(stop, node),
    }
}

fn same_type(
    parts: &ProgramParts,
    left: &ValueType,
    right: &ValueType,
    bounds: &Bounds,
    site: &NodeKey,
) -> Result<bool, ProgramRefusal> {
    parts
        .types
        .same_type(left, right, bounds)
        .map_err(|stop| ProgramRefusal::stopped(stop, Some(site)))
}

pub(super) fn validate(
    parts: &ProgramParts,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<(), ProgramRefusal> {
    validate_layout(parts, bounds, storage)?;
    let mut function_scratch = preparation_lease(storage, None)?;
    let mut functions = preparation_vec(parts.functions.len(), &mut function_scratch, None)?;
    let ranks = NodeRankTable::build_bounded(
        parts.functions.iter().map(|function| &function.key),
        parts.functions.len(),
        bounds,
        storage,
    )
    .map_err(|stop| ProgramRefusal::stopped(stop, None))?;
    for function in &parts.functions {
        functions.push((
            preparation_rank(&ranks, &function.key, bounds)?,
            &function.key,
        ));
    }
    drop(ranks);
    preparation_sort(&mut functions, |left, right| {
        bounds
            .poll()
            .map_err(|stop| ProgramRefusal::stopped(stop, Some(left.1)))?;
        Ok(left.0.cmp(&right.0))
    })?;
    for pair in functions.windows(2) {
        if let [left, right] = pair {
            bounds
                .poll()
                .map_err(|stop| ProgramRefusal::stopped(stop, Some(left.1)))?;
            if left.0 == right.0 {
                return Err(refusal(Code::DuplicateKey, Some(left.1)));
            }
        }
    }
    drop(functions);
    drop(function_scratch);
    for function in &parts.functions {
        for value_type in function.parameters.iter().chain([&function.result]) {
            parts
                .types
                .try_check_type(value_type, bounds, storage)
                .map_err(|error| type_refusal(error, Some(&function.key)))?;
        }
        expression(parts, function.body, &function.key)?;
    }
    for value in &parts.expressions {
        parts
            .types
            .try_check_type(&value.value_type, bounds, storage)
            .map_err(|error| type_refusal(error, Some(&value.key)))?;
        match &value.operation {
            Operation::Literal(literal) => {
                if !parts
                    .types
                    .admits(&value.value_type, literal, bounds, storage)
                    .map_err(|cause| ProgramRefusal {
                        membership_failure: Some(cause),
                        ..refusal(Code::Membership, Some(&value.key))
                    })?
                {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                }
            }
            Operation::Argument { function, position } => {
                let owner = parts
                    .functions
                    .get(function.0)
                    .ok_or_else(|| refusal(Code::InvalidReference, Some(&value.key)))?;
                let expected = owner
                    .parameters
                    .get(*position)
                    .ok_or_else(|| refusal(Code::InvalidReference, Some(&value.key)))?;
                if !same_type(parts, expected, &value.value_type, bounds, &value.key)? {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                }
            }
            Operation::Local(binding) => {
                if parts.functions.get(binding.function.0).is_none() {
                    return Err(refusal(Code::InvalidBinding, Some(&value.key)));
                }
            }
            Operation::Let {
                binding,
                value: initializer,
                body,
            } => {
                if parts.functions.get(binding.function.0).is_none() {
                    return Err(refusal(Code::InvalidBinding, Some(&value.key)));
                }
                expression(parts, *initializer, &value.key)?;
                expression(parts, *body, &value.key)?;
            }
            Operation::Call {
                function,
                arguments,
            } => {
                let callee = parts
                    .functions
                    .get(function.0)
                    .ok_or_else(|| refusal(Code::InvalidReference, Some(&value.key)))?;
                if callee.parameters.len() != arguments.len() {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                }
                for argument in arguments {
                    expression(parts, *argument, &value.key)?;
                }
            }
            Operation::TupleElement {
                value: receiver,
                position,
            } => {
                let receiver = expression(parts, *receiver, &value.key)?;
                let ValueType::Composite(key) = &receiver.value_type else {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                };
                let declaration = parts
                    .types
                    .composite(key, bounds, storage)
                    .map_err(|stop| ProgramRefusal::stopped(stop, Some(&value.key)))?
                    .ok_or_else(|| refusal(Code::TypeMismatch, Some(&value.key)))?;
                let CompositeShape::Tuple(positions) = declaration.shape() else {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                };
                let expected = positions
                    .get(*position)
                    .ok_or_else(|| refusal(Code::InvalidReference, Some(&value.key)))?;
                if !same_type(parts, expected, &value.value_type, bounds, &value.key)? {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                }
            }
            Operation::RecordField {
                value: receiver,
                member,
            } => {
                let receiver = expression(parts, *receiver, &value.key)?;
                let ValueType::Composite(key) = &receiver.value_type else {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                };
                bounds
                    .poll()
                    .map_err(|stop| ProgramRefusal::stopped(stop, Some(&value.key)))?;
                if member.owner() != &MemberOwner::Node(key.clone()) {
                    return Err(refusal(Code::InvalidReference, Some(&value.key)));
                }
                let declaration = parts
                    .types
                    .composite(key, bounds, storage)
                    .map_err(|stop| ProgramRefusal::stopped(stop, Some(&value.key)))?
                    .ok_or_else(|| refusal(Code::TypeMismatch, Some(&value.key)))?;
                if !matches!(declaration.shape(), CompositeShape::Record(_)) {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                }
            }
            Operation::SequenceFold {
                sequence,
                initial,
                accumulator,
                item,
                body,
            } => {
                let source = expression(parts, *sequence, &value.key)?;
                if !matches!(&source.value_type, ValueType::Collection(value) if value.kind() == CollectionKind::Sequence)
                    || accumulator == item
                    || accumulator.function != item.function
                    || parts.functions.get(accumulator.function.0).is_none()
                {
                    return Err(refusal(Code::InvalidBinding, Some(&value.key)));
                }
                expression(parts, *initial, &value.key)?;
                expression(parts, *body, &value.key)?;
            }
            Operation::SequenceMap {
                sequence,
                item,
                body,
            }
            | Operation::SequenceFilter {
                sequence,
                item,
                predicate: body,
            } => {
                let source = expression(parts, *sequence, &value.key)?;
                let ValueType::Collection(source_type) = &source.value_type else {
                    return Err(refusal(Code::InvalidBinding, Some(&value.key)));
                };
                if source_type.kind() != CollectionKind::Sequence
                    || parts.functions.get(item.function.0).is_none()
                {
                    return Err(refusal(Code::InvalidBinding, Some(&value.key)));
                }
                let scoped = expression(parts, *body, &value.key)?;
                let ValueType::Collection(result) = &value.value_type else {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                };
                let expected = if matches!(value.operation, Operation::SequenceMap { .. }) {
                    &scoped.value_type
                } else {
                    if !same_type(
                        parts,
                        &scoped.value_type,
                        &ValueType::Boolean,
                        bounds,
                        &value.key,
                    )? {
                        return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                    }
                    source_type.element()
                };
                if result.kind() != CollectionKind::Sequence
                    || !same_type(parts, result.element(), expected, bounds, &value.key)?
                {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                }
            }
            Operation::Equality { left, right, .. } => {
                expression(parts, *left, &value.key)?;
                expression(parts, *right, &value.key)?;
                if !same_type(
                    parts,
                    &value.value_type,
                    &ValueType::Boolean,
                    bounds,
                    &value.key,
                )? {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                }
            }
            Operation::Union { positions, .. }
            | Operation::Sequence {
                elements: positions,
            } => {
                for child in positions {
                    expression(parts, *child, &value.key)?;
                }
            }
            Operation::UnionIs {
                value: receiver,
                variant,
            }
            | Operation::UnionPayload {
                value: receiver,
                variant,
                ..
            } => {
                let receiver = expression(parts, *receiver, &value.key)?;
                let ValueType::Composite(key) = &receiver.value_type else {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                };
                let (_, member) = parts
                    .types
                    .union_member(key, variant, bounds)
                    .map_err(|stop| ProgramRefusal::stopped(stop, Some(&value.key)))?
                    .filter(|(_, member)| member.member().is_some())
                    .ok_or_else(|| refusal(Code::InvalidReference, Some(&value.key)))?;
                let expected = if let Operation::UnionPayload { position, .. } = value.operation {
                    member
                        .positions()
                        .get(position)
                        .ok_or_else(|| refusal(Code::InvalidReference, Some(&value.key)))?
                } else {
                    &ValueType::Boolean
                };
                if !same_type(parts, expected, &value.value_type, bounds, &value.key)? {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                }
            }
            Operation::SequenceSize { value: receiver }
            | Operation::SequenceFlatten { value: receiver } => {
                let receiver = expression(parts, *receiver, &value.key)?;
                let ValueType::Collection(collection) = &receiver.value_type else {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                };
                if collection.kind() != CollectionKind::Sequence {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                }
                if matches!(value.operation, Operation::SequenceSize { .. }) {
                    if !same_type(
                        parts,
                        &value.value_type,
                        &ValueType::Integer,
                        bounds,
                        &value.key,
                    )? {
                        return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                    }
                } else {
                    let (ValueType::Collection(inner), ValueType::Collection(result)) =
                        (collection.element(), &value.value_type)
                    else {
                        return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                    };
                    if inner.kind() != CollectionKind::Sequence
                        || result.kind() != CollectionKind::Sequence
                        || !same_type(parts, inner.element(), result.element(), bounds, &value.key)?
                    {
                        return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                    }
                }
            }
            Operation::Record { fields } => {
                for (_, child) in fields {
                    expression(parts, *child, &value.key)?;
                }
            }
            Operation::Tuple { positions } => {
                for child in positions {
                    expression(parts, *child, &value.key)?;
                }
            }
            Operation::IntegerAdd { left, right }
            | Operation::IntegerSubtract { left, right }
            | Operation::IntegerMultiply { left, right }
            | Operation::IntegerOrder { left, right, .. } => {
                integer_operands(parts, value, &[*left, *right], bounds)?;
            }
            Operation::IntegerNegate { value: child } => {
                integer_operands(parts, value, &[*child], bounds)?;
            }
            Operation::BooleanNot { value: child } => {
                boolean_operands(parts, value, &[*child], bounds)?;
            }
            Operation::BooleanAnd { left, right } | Operation::BooleanOr { left, right } => {
                boolean_operands(parts, value, &[*left, *right], bounds)?;
            }
            Operation::If {
                condition,
                when_true,
                when_false,
            } => {
                let condition = expression(parts, *condition, &value.key)?;
                if !same_type(
                    parts,
                    &condition.value_type,
                    &ValueType::Boolean,
                    bounds,
                    &value.key,
                )? {
                    return Err(refusal(Code::TypeMismatch, Some(&value.key)));
                }
                expression(parts, *when_true, &value.key)?;
                expression(parts, *when_false, &value.key)?;
            }
        }
    }
    let (owners, _owner_scratch) = validate_expression_graph(parts, bounds, storage)?;
    let mut expression_scratch = preparation_lease(storage, None)?;
    let mut expressions = preparation_vec(parts.expressions.len(), &mut expression_scratch, None)?;
    let ranks = NodeRankTable::build_bounded(
        parts.expressions.iter().map(|value| &value.key),
        parts.expressions.len(),
        bounds,
        storage,
    )
    .map_err(|stop| ProgramRefusal::stopped(stop, None))?;
    for (value, owner) in parts.expressions.iter().zip(&owners) {
        let rank = preparation_rank(&ranks, &value.key, bounds)?;
        expressions.push((rank, &value.key, value.body_path.as_slice(), *owner));
    }
    drop(ranks);
    preparation_sort(&mut expressions, |left, right| {
        bounds
            .poll()
            .map_err(|stop| ProgramRefusal::stopped(stop, Some(left.1)))?;
        let rank = left.0.cmp(&right.0);
        if !rank.is_eq() {
            return Ok(rank);
        }
        let path = preparation_order(left.2, right.2, bounds, Some(left.1))?;
        Ok(path.then_with(|| {
            left.3
                .function
                .map(|id| id.0)
                .cmp(&right.3.function.map(|id| id.0))
        }))
    })?;
    for pair in expressions.windows(2) {
        if let [left, right] = pair {
            bounds
                .poll()
                .map_err(|stop| ProgramRefusal::stopped(stop, Some(left.1)))?;
            if left.0 == right.0
                && preparation_order(left.2, right.2, bounds, Some(left.1))?.is_eq()
                && (left.3.mixed
                    || right.3.mixed
                    || left.3.function.is_none()
                    || right.3.function.is_none()
                    || left.3.function == right.3.function)
            {
                return Err(refusal(Code::DuplicateKey, Some(left.1)));
            }
        }
    }
    for (index, function) in parts.functions.iter().enumerate() {
        let owner = owners
            .get(function.body.0)
            .ok_or_else(|| refusal(Code::InvalidReference, Some(&function.key)))?;
        if owner.mixed || owner.function.is_some_and(|id| id != FunctionId(index)) {
            return Err(refusal(
                if owner.local {
                    Code::InvalidBinding
                } else {
                    Code::ForeignArgument
                },
                Some(&function.key),
            ));
        }
    }
    Ok(())
}

fn integer_operands(
    parts: &ProgramParts,
    node: &Expression,
    children: &[ExpressionId],
    bounds: &Bounds,
) -> Result<(), ProgramRefusal> {
    let order = matches!(node.operation, Operation::IntegerOrder { .. });
    if if order {
        !same_type(
            parts,
            &node.value_type,
            &ValueType::Boolean,
            bounds,
            &node.key,
        )?
    } else {
        !matches!(node.value_type, ValueType::Integer | ValueType::Int(_))
    } {
        return Err(refusal(Code::TypeMismatch, Some(&node.key)));
    }
    for child in children {
        let child = expression(parts, *child, &node.key)?;
        if !matches!(child.value_type, ValueType::Integer | ValueType::Int(_)) {
            return Err(refusal(Code::TypeMismatch, Some(&node.key)));
        }
    }
    Ok(())
}

fn boolean_operands(
    parts: &ProgramParts,
    node: &Expression,
    arguments: &[ExpressionId],
    bounds: &Bounds,
) -> Result<(), ProgramRefusal> {
    if !same_type(
        parts,
        &ValueType::Boolean,
        &node.value_type,
        bounds,
        &node.key,
    )? {
        return Err(refusal(Code::TypeMismatch, Some(&node.key)));
    }
    for id in arguments {
        let argument = expression(parts, *id, &node.key)?;
        if !same_type(
            parts,
            &ValueType::Boolean,
            &argument.value_type,
            bounds,
            &node.key,
        )? {
            return Err(refusal(Code::TypeMismatch, Some(&node.key)));
        }
    }
    Ok(())
}

fn validate_layout(
    parts: &ProgramParts,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<(), ProgramRefusal> {
    let layout = &parts.layout;
    let invalid = || refusal(Code::InvalidLayout, Some(&layout.root));
    if layout.package_lock.is_empty()
        || layout.occurrence.is_empty()
        || layout.subject.is_empty()
        || layout.profile.is_empty()
        || layout.clock_binding.is_empty()
        || layout.admitted_order.is_empty()
        || layout.progress_context.is_empty()
        || layout.counter.is_empty()
        || !(1..=64).contains(&layout.counter_width_bits)
        || u128::from(layout.max_reading_gap)
            >= 1_u128
                .checked_shl(u32::from(layout.counter_width_bits))
                .ok_or_else(invalid)?
        || layout.max_event_rate.numerator() <= &Integer::zero()
        || layout.uncertainty.numerator() < &Integer::zero()
        || layout
            .buffers
            .iter()
            .any(|buffer| buffer.capacity <= Integer::zero())
        || layout.activation_capacity < Integer::zero()
    {
        return Err(invalid());
    }
    let mut unit_id = None;
    for id in parts.types.units().ids() {
        bounds
            .poll()
            .map_err(|stop| ProgramRefusal::stopped(stop, Some(&layout.tick_unit)))?;
        if id.declared_key() == Some(&layout.tick_unit) {
            unit_id = Some(id);
            break;
        }
    }
    let unit_id = unit_id.ok_or_else(invalid)?;
    let Some(QuantityUnit::Declared(unit)) = parts.types.units().get(unit_id) else {
        return Err(invalid());
    };
    bounds
        .poll()
        .map_err(|stop| ProgramRefusal::stopped(stop, Some(&layout.tick_unit)))?;
    if unit.dimension_node() != layout.time_dimension {
        return Err(invalid());
    }
    for pair in layout.buffers.windows(2) {
        let [left, right] = pair else {
            return Err(invalid());
        };
        bounds
            .poll()
            .map_err(|stop| ProgramRefusal::stopped(stop, Some(&left.owner)))?;
        if left.owner >= right.owner {
            return Err(invalid());
        }
    }
    for binding in [
        &layout.state,
        &layout.inputs,
        &layout.scope,
        &layout.results,
        &layout.step_result,
    ] {
        parts
            .types
            .try_check_type(&binding.value_type, bounds, storage)
            .map_err(|error| type_refusal(error, Some(&binding.key)))?;
    }
    for binding in [&layout.state, &layout.inputs, &layout.scope] {
        bounds
            .poll()
            .map_err(|stop| ProgramRefusal::stopped(stop, Some(&binding.key)))?;
        if binding.value_type != ValueType::Composite(binding.key.clone())
            || !matches!(
                parts
                    .types
                    .composite(&binding.key, bounds, storage)
                    .map_err(|stop| ProgramRefusal::stopped(stop, Some(&binding.key)))?
                    .map(|declaration| declaration.shape()),
                Some(CompositeShape::Record(_))
            )
        {
            return Err(refusal(Code::TypeMismatch, Some(&binding.key)));
        }
    }
    validate_state(parts, bounds, storage)?;
    let ValueType::Collection(results) = &layout.results.value_type else {
        return Err(invalid());
    };
    if results.kind() != CollectionKind::Sequence {
        return Err(invalid());
    }
    let ValueType::Composite(tuple_key) = &layout.step_result.value_type else {
        return Err(invalid());
    };
    bounds
        .poll()
        .map_err(|stop| ProgramRefusal::stopped(stop, Some(tuple_key)))?;
    if tuple_key != &layout.step_result.key {
        return Err(invalid());
    }
    let Some(CompositeShape::Tuple(positions)) = parts
        .types
        .composite(tuple_key, bounds, storage)
        .map_err(|stop| ProgramRefusal::stopped(stop, Some(tuple_key)))?
        .map(|declaration| declaration.shape())
    else {
        return Err(invalid());
    };
    let [state_position, results_position] = positions.as_slice() else {
        return Err(invalid());
    };
    if !same_type(
        parts,
        state_position,
        &layout.state.value_type,
        bounds,
        &layout.step_result.key,
    )? || !same_type(
        parts,
        results_position,
        &layout.results.value_type,
        bounds,
        &layout.step_result.key,
    )? {
        return Err(invalid());
    }
    let state = &layout.state.value_type;
    let result = &layout.step_result.value_type;
    let entries = layout.entries;
    let integer_type = ValueType::Integer;
    let signatures: [(FunctionId, &[&ValueType], &ValueType); 4] = [
        (entries.init, &[], state),
        (
            entries.on_event,
            &[state, &integer_type, &layout.inputs.value_type],
            result,
        ),
        (
            entries.on_watermark,
            &[state, &integer_type, &layout.scope.value_type],
            result,
        ),
        (entries.on_gap, &[state, &integer_type], result),
    ];
    for (entry, parameters, expected_result) in signatures {
        let function = parts.functions.get(entry.0).ok_or_else(invalid)?;
        if function.parameters.len() != parameters.len() {
            return Err(refusal(Code::TypeMismatch, Some(&function.key)));
        }
        for (actual, expected) in function.parameters.iter().zip(parameters) {
            if !same_type(parts, actual, expected, bounds, &function.key)? {
                return Err(refusal(Code::TypeMismatch, Some(&function.key)));
            }
        }
        if !same_type(
            parts,
            &function.result,
            expected_result,
            bounds,
            &function.key,
        )? {
            return Err(refusal(Code::TypeMismatch, Some(&function.key)));
        }
    }
    Ok(())
}

fn validate_state(
    parts: &ProgramParts,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<(), ProgramRefusal> {
    let state = &parts.layout.state;
    let invalid = || refusal(Code::TypeMismatch, Some(&state.key));
    let Some(CompositeShape::Record(fields)) = parts
        .types
        .composite(&state.key, bounds, storage)
        .map_err(|stop| ProgramRefusal::stopped(stop, Some(&state.key)))?
        .map(|declaration| declaration.shape())
    else {
        return Err(invalid());
    };
    let [now, history_start, buffers @ .., activations, event_position] = fields.as_slice() else {
        return Err(invalid());
    };
    if fields
        .iter()
        .any(|field| field.presence() != Presence::Required)
        || now.name() != "now"
        || history_start.name() != "history_start"
        || activations.name() != "activations"
        || event_position.name() != "event_position"
        || buffers.len() != parts.layout.buffers.len()
    {
        return Err(invalid());
    }
    for field in [now, history_start, event_position] {
        if !same_type(
            parts,
            field.value_type(),
            &ValueType::Integer,
            bounds,
            &state.key,
        )? {
            return Err(invalid());
        }
    }
    for (index, field) in buffers.iter().enumerate() {
        let Some(suffix) = field.name().strip_prefix("buffer_") else {
            return Err(invalid());
        };
        if suffix.is_empty()
            || !suffix.bytes().all(|byte| byte.is_ascii_digit())
            || (suffix.len() > 1 && suffix.starts_with('0'))
            || suffix.parse::<usize>().ok() != Some(index)
        {
            return Err(invalid());
        }
    }
    for field in buffers.iter().chain([activations]) {
        let ValueType::Collection(collection) = field.value_type() else {
            return Err(invalid());
        };
        if collection.kind() != CollectionKind::Sequence {
            return Err(invalid());
        }
    }
    Ok(())
}

fn expression<'a>(
    parts: &'a ProgramParts,
    id: ExpressionId,
    source: &NodeKey,
) -> Result<&'a Expression, ProgramRefusal> {
    parts
        .expressions
        .get(id.0)
        .ok_or_else(|| refusal(Code::InvalidReference, Some(source)))
}

#[derive(Clone, Copy)]
struct BindingOwner {
    function: Option<FunctionId>,
    mixed: bool,
    local: bool,
}

impl BindingOwner {
    const NONE: Self = Self {
        function: None,
        mixed: false,
        local: false,
    };
    fn one(function: FunctionId, local: bool) -> Self {
        Self {
            function: Some(function),
            mixed: false,
            local,
        }
    }
    fn merge(self, other: Self) -> Self {
        Self {
            function: self.function.or(other.function),
            mixed: self.mixed
                || other.mixed
                || matches!((self.function, other.function), (Some(a), Some(b)) if a != b),
            local: self.local || other.local,
        }
    }
}

fn operands(
    value: &Expression,
    mut visit: impl FnMut(ExpressionId) -> Result<(), ProgramRefusal>,
) -> Result<(), ProgramRefusal> {
    match &value.operation {
        Operation::Literal(_) | Operation::Argument { .. } | Operation::Local(_) => {}
        Operation::SequenceFold {
            sequence,
            initial,
            body,
            ..
        } => {
            visit(*body)?;
            visit(*initial)?;
            visit(*sequence)?;
        }
        Operation::SequenceMap { sequence, body, .. } => {
            visit(*body)?;
            visit(*sequence)?;
        }
        Operation::SequenceFilter {
            sequence,
            predicate,
            ..
        } => {
            visit(*predicate)?;
            visit(*sequence)?;
        }
        Operation::Record { fields } => {
            for (_, child) in fields.iter().rev() {
                visit(*child)?;
            }
        }
        Operation::Tuple { positions }
        | Operation::Union { positions, .. }
        | Operation::Sequence {
            elements: positions,
        } => {
            for child in positions.iter().rev() {
                visit(*child)?;
            }
        }
        Operation::Let { value, body, .. } => {
            visit(*body)?;
            visit(*value)?;
        }
        Operation::Call { arguments, .. } => {
            for argument in arguments.iter().rev() {
                visit(*argument)?;
            }
        }
        Operation::BooleanNot { value }
        | Operation::IntegerNegate { value }
        | Operation::SequenceSize { value }
        | Operation::SequenceFlatten { value }
        | Operation::UnionIs { value, .. }
        | Operation::UnionPayload { value, .. }
        | Operation::TupleElement { value, .. }
        | Operation::RecordField { value, .. } => visit(*value)?,
        Operation::BooleanAnd { left, right }
        | Operation::BooleanOr { left, right }
        | Operation::IntegerAdd { left, right }
        | Operation::IntegerSubtract { left, right }
        | Operation::IntegerMultiply { left, right }
        | Operation::IntegerOrder { left, right, .. }
        | Operation::Equality { left, right, .. } => {
            visit(*right)?;
            visit(*left)?;
        }
        Operation::If {
            condition,
            when_true,
            when_false,
        } => {
            visit(*when_false)?;
            visit(*when_true)?;
            visit(*condition)?;
        }
    }
    Ok(())
}

fn validate_expression_graph(
    parts: &ProgramParts,
    bounds: &Bounds,
    storage: &StorageBudget,
) -> Result<(Vec<BindingOwner>, StorageLease), ProgramRefusal> {
    let mut color_scratch = preparation_lease(storage, None)?;
    let mut colors = preparation_vec(parts.expressions.len(), &mut color_scratch, None)?;
    colors.resize(parts.expressions.len(), 0_u8);
    let mut owner_scratch = preparation_lease(storage, None)?;
    let mut owners = preparation_vec(parts.expressions.len(), &mut owner_scratch, None)?;
    owners.resize(parts.expressions.len(), BindingOwner::NONE);
    let mut pending_scratch = preparation_lease(storage, None)?;
    let mut pending = Vec::new();
    let push = |pending: &mut Vec<_>, lease: &mut StorageLease, item, node: Option<&NodeKey>| {
        bounds
            .poll()
            .map_err(|stop| ProgramRefusal::stopped(stop, node))?;
        if pending.len() == pending.capacity() {
            let capacity = pending
                .capacity()
                .max(1)
                .checked_mul(2)
                .ok_or_else(|| preparation_capacity(node))?;
            reserve_preparation(pending, lease, capacity, node)?;
        }
        pending.push(item);
        Ok::<(), ProgramRefusal>(())
    };
    for root in 0..parts.expressions.len() {
        bounds.poll().map_err(|stop| {
            ProgramRefusal::stopped(stop, parts.expressions.get(root).map(|node| &node.key))
        })?;
        if colors.get(root) == Some(&2) {
            continue;
        }
        push(
            &mut pending,
            &mut pending_scratch,
            (ExpressionId(root), false),
            parts.expressions.get(root).map(|node| &node.key),
        )?;
        while let Some((id, leaving)) = pending.pop() {
            let value = parts
                .expressions
                .get(id.0)
                .ok_or_else(|| refusal(Code::InvalidReference, None))?;
            bounds
                .poll()
                .map_err(|stop| ProgramRefusal::stopped(stop, Some(&value.key)))?;
            if leaving {
                let mut binding = match &value.operation {
                    Operation::Argument { function, .. } => BindingOwner::one(*function, false),
                    Operation::SequenceFold {
                        accumulator, item, ..
                    } => BindingOwner::one(accumulator.function, true)
                        .merge(BindingOwner::one(item.function, true)),
                    Operation::SequenceMap { item, .. }
                    | Operation::SequenceFilter { item, .. } => {
                        BindingOwner::one(item.function, true)
                    }
                    Operation::Local(binding) | Operation::Let { binding, .. } => {
                        BindingOwner::one(binding.function, true)
                    }
                    _ => BindingOwner::NONE,
                };
                operands(value, |child| {
                    bounds
                        .poll()
                        .map_err(|stop| ProgramRefusal::stopped(stop, Some(&value.key)))?;
                    let owner = owners
                        .get(child.0)
                        .ok_or_else(|| refusal(Code::InvalidReference, Some(&value.key)))?;
                    binding = binding.merge(*owner);
                    Ok(())
                })?;
                *owners
                    .get_mut(id.0)
                    .ok_or_else(|| refusal(Code::InvalidReference, None))? = binding;
                *colors
                    .get_mut(id.0)
                    .ok_or_else(|| refusal(Code::InvalidReference, None))? = 2;
                continue;
            }
            let color = colors
                .get_mut(id.0)
                .ok_or_else(|| refusal(Code::InvalidReference, Some(&value.key)))?;
            if *color == 2 {
                continue;
            }
            if *color == 1 {
                return Err(refusal(Code::ExpressionCycle, Some(&value.key)));
            }
            *color = 1;
            push(
                &mut pending,
                &mut pending_scratch,
                (id, true),
                Some(&value.key),
            )?;
            operands(value, |child| {
                push(
                    &mut pending,
                    &mut pending_scratch,
                    (child, false),
                    Some(&value.key),
                )
            })?;
        }
    }
    Ok((owners, owner_scratch))
}

#[cfg(test)]
mod tests {
    use super::*;
    use filament_exact::{
        CancelCause, IllTyped, IllTypedCause, Needed, PhysicalStop, Stop, StorageClass,
    };
    use filament_semantic_value::declaration::EnvironmentError;
    use ix_trace_rs::trace;

    #[trace("TC-200", "FR-276-AC-14")]
    #[test]
    fn native_type_projection_preserves_stop_cause() {
        for stop in [
            Stop::Physical(PhysicalStop::WorkspaceLimit {
                class: StorageClass::Workspace,
                bound: 6,
                requested: Needed::Exact(7),
            }),
            Stop::Physical(PhysicalStop::Allocation {
                requested_bytes: 19,
            }),
            Stop::Cancelled {
                cause: CancelCause::Deadline,
            },
        ] {
            let refusal = type_refusal(TypeCheckError::Stopped(stop.clone()), None);
            assert_eq!(refusal.code, Code::Membership);
            assert_eq!(refusal.node, None);
            assert_eq!(
                refusal.membership_failure,
                Some(EnvironmentError::Stopped(stop))
            );
        }
        for cause in [
            IllTypedCause::TypeMismatch,
            IllTypedCause::OperatorIneligible,
        ] {
            let refusal = type_refusal(TypeCheckError::Refused(IllTyped { cause }), None);
            assert_eq!(refusal.code, Code::TypeMismatch);
            assert_eq!(refusal.node, None);
            assert_eq!(refusal.membership_failure, None);
        }
    }
}
