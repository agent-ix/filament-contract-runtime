// SPDX-License-Identifier: AGPL-3.0-or-later
//! Atomic entry execution over the retained canonical state.

use filament_exact::{
    Bounds, Cancel, FieldValue, Integer, IntegerArithmetic, Outcome, Value, ValueArc,
};
use ix_trace_rs::implements;

use super::{
    budget::RetainedLease,
    executor::{build_failure, retain_progress, retain_value, state_defect},
    input, vm, Event, FunctionId, InputRefusal, Monitor, MonitorFailure, MonitorFailureCode,
    MonitorStep, Reading, Watermark,
};

impl Monitor {
    /// Validate an associated reading without executing an entry or moving the baseline.
    pub fn poll(&self, reading: Reading<'_>) -> Result<(), MonitorFailure> {
        self.ready()?;
        input::reading(&self.program, reading)
    }

    /// Execute an independently admitted inclusive progress assertion atomically.
    ///
    /// A resource stop leaves state and progress unchanged and the assertion unconsumed.
    /// Polling and watermark execution never move the event-reading baseline.
    #[implements("FR-276-AC-8", "FR-276-AC-10", "interface-003-AC-3")]
    pub fn watermark(
        &mut self,
        watermark: Watermark<'_>,
        cancel: &Cancel,
    ) -> Result<MonitorStep, MonitorFailure> {
        self.ready()?;
        input::context(&self.program, watermark.context)?;
        if watermark.progress_context != self.program.layout().progress_context.as_ref() {
            return Err(input::refused(InputRefusal::ProgressContext));
        }
        if watermark.assertion.is_empty() {
            return Err(input::refused(InputRefusal::MissingProgress));
        }
        if self
            .progress
            .as_ref()
            .is_some_and(|previous| watermark.inclusive_boundary < previous)
        {
            return Err(input::refused(InputRefusal::ProgressRegression));
        }
        let bounds = Bounds::new(self.budget.scalar, cancel.clone());
        let workspace = self
            .machine
            .workspace()
            .map_err(|stop| self.failed(stop.into()))?;
        let progress_lease = retain_progress(watermark.inclusive_boundary, &bounds, &self.retained)
            .map_err(|failure| self.failed(failure))?;
        let boundary = match filament_exact::evaluate_integer_arithmetic(
            IntegerArithmetic::Add(watermark.inclusive_boundary, &Integer::zero()),
            None,
            &bounds,
            &workspace.storage,
        ) {
            Outcome::Completed(value) => Value::Integer(value),
            Outcome::Stopped(stop) => return Err(self.failed(vm::Failure::Kernel(stop))),
        };
        let function = self.program.layout().entries.on_watermark;
        let value = self
            .machine
            .invoke_with_input(
                &self.program,
                function,
                &[&self.state, &boundary, watermark.scope],
                Some((watermark.scope, &self.program.layout().scope.value_type)),
                self.budget,
                &bounds,
                &workspace,
            )
            .map_err(|failure| self.failed(failure))?;
        let (state, results, state_lease, results_lease) =
            self.step_values(&value, function, &bounds, &workspace)?;
        let Value::Integer(boundary) = boundary else {
            return Err(self.failed(vm::Failure::Invariant {
                site: vm::Site::Function(function),
                cause: vm::Broken::ValueStack,
            }));
        };
        self.state = state;
        self.state_lease = state_lease;
        self.progress = Some(boundary);
        self.progress_lease = Some(progress_lease);
        Ok(MonitorStep {
            program: ValueArc::clone(&self.program),
            results,
            _storage: results_lease,
        })
    }

    /// Consume one admitted event atomically, using a width-aware modular delta.
    ///
    /// The first event executes on_event with zero delta. A later gap executes
    /// on_gap instead; only a completed entry replaces the reading baseline.
    #[implements("FR-276-AC-8", "FR-276-AC-10", "interface-003-AC-3")]
    pub fn event(
        &mut self,
        event: Event<'_>,
        cancel: &Cancel,
    ) -> Result<MonitorStep, MonitorFailure> {
        self.ready()?;
        input::reading(&self.program, event.reading)?;
        let layout = self.program.layout();
        let delta = match self.baseline {
            None => 0,
            Some(previous) => {
                let difference = event.reading.value.wrapping_sub(previous);
                if layout.counter_width_bits == 64 {
                    difference
                } else {
                    let mask = 1_u64
                        .checked_shl(u32::from(layout.counter_width_bits))
                        .and_then(|width| width.checked_sub(1))
                        .ok_or_else(|| input::refused(InputRefusal::Width))?;
                    difference & mask
                }
            }
        };
        let delta_value = Value::Integer(filament_exact::Integer::from(delta));
        let bounds = Bounds::new(self.budget.scalar, cancel.clone());
        let workspace = self
            .machine
            .workspace()
            .map_err(|stop| build_failure(&self.program, stop.into()))?;
        let gap = self.baseline.is_some() && delta > layout.max_reading_gap;
        let function = if gap {
            layout.entries.on_gap
        } else {
            layout.entries.on_event
        };
        delta_value
            .checked_retained_bytes(&bounds, &workspace.storage)
            .map_err(|stop| build_failure(&self.program, vm::Failure::Kernel(stop)))?;
        // Both routes admit the event captures before any source body executes.
        // The gap entry deliberately receives no event and owns all affected-instance semantics.
        let value = if gap {
            self.machine.invoke_with_input(
                &self.program,
                function,
                &[&self.state, &delta_value],
                Some((event.inputs, &layout.inputs.value_type)),
                self.budget,
                &bounds,
                &workspace,
            )
        } else {
            self.machine.invoke_with_input(
                &self.program,
                function,
                &[&self.state, &delta_value, event.inputs],
                Some((event.inputs, &layout.inputs.value_type)),
                self.budget,
                &bounds,
                &workspace,
            )
        }
        .map_err(|failure| self.failed(failure))?;
        let (state, results, state_lease, results_lease) =
            self.step_values(&value, function, &bounds, &workspace)?;
        self.state = state;
        self.state_lease = state_lease;
        self.baseline = Some(event.reading.value);
        Ok(MonitorStep {
            program: ValueArc::clone(&self.program),
            results,
            _storage: results_lease,
        })
    }

    fn ready(&self) -> Result<(), MonitorFailure> {
        if self.terminated {
            return Err(input::refused(InputRefusal::Terminated));
        }
        Ok(())
    }

    fn failed(&mut self, failure: vm::Failure) -> MonitorFailure {
        let failure = build_failure(&self.program, failure);
        if failure.code == MonitorFailureCode::Invariant {
            self.terminated = true;
        }
        failure
    }

    fn step_values(
        &mut self,
        value: &Value,
        function: FunctionId,
        bounds: &Bounds,
        workspace: &vm::InvocationWorkspace,
    ) -> Result<(Value, Value, RetainedLease, RetainedLease), MonitorFailure> {
        if let Value::Composite(tuple) = value {
            if let (
                Some(FieldValue::Present(Value::Composite(state))),
                Some(FieldValue::Present(Value::Collection(results))),
            ) = (tuple.slots().first(), tuple.slots().get(1))
            {
                let state = Value::Composite(state.clone());
                let results = Value::Collection(results.clone());
                if let Some(cause) = state_defect(self.program.layout(), &state) {
                    return Err(self.failed(vm::Failure::Invariant {
                        site: vm::Site::Function(function),
                        cause,
                    }));
                }
                let state_lease = retain_value(&state, bounds, &workspace.storage, &self.retained)
                    .map_err(|failure| self.failed(failure))?;
                let results_lease =
                    retain_value(&results, bounds, &workspace.storage, &self.retained)
                        .map_err(|failure| self.failed(failure))?;
                bounds
                    .poll()
                    .map_err(|stop| self.failed(vm::Failure::Kernel(stop)))?;
                return Ok((state, results, state_lease, results_lease));
            }
        }
        Err(self.failed(vm::Failure::Invariant {
            site: vm::Site::Function(function),
            cause: vm::Broken::ValueStack,
        }))
    }

    /// Last successfully consumed event reading, absent before the first event.
    pub const fn baseline(&self) -> Option<u64> {
        self.baseline
    }
}
