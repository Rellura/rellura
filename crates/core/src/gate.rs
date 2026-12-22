// SPDX-License-Identifier: GPL-3.0-or-later
//! The window opens after the everyday route scenarios, not after a soak on one sink.

use crate::output::{other_programs_audible, resolve_route, OutputProfile, SinkClass};
use crate::playback::{PlaybackState, TrackId, Transport};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScenarioReport {
    pub default_sink_without_choice: bool,
    pub other_programs_audible: bool,
    pub bluetooth_not_native_exclusive: bool,
    pub sink_loss_pauses: bool,
    pub sink_return_resumes: bool,
}

impl ScenarioReport {
    #[must_use]
    pub fn everyday_passed(&self) -> bool {
        self.default_sink_without_choice
            && self.other_programs_audible
            && self.bluetooth_not_native_exclusive
            && self.sink_loss_pauses
            && self.sink_return_resumes
    }
}

/// Runs the five everyday scenarios against the transport and the route resolver.
#[must_use]
pub fn evaluate_everyday_scenarios() -> ScenarioReport {
    let default = resolve_route(OutputProfile::Adaptive, SinkClass::SystemDefault);
    let bluetooth = resolve_route(OutputProfile::NativeExclusive, SinkClass::Bluetooth);

    let mut transport = Transport::new();
    transport.load(TrackId::new("scenario"));
    transport.play();
    transport.sink_lost();
    let sink_loss_pauses = transport.state() == PlaybackState::Paused;
    transport.sink_returned();
    let sink_return_resumes = transport.state() == PlaybackState::Playing;

    ScenarioReport {
        default_sink_without_choice: default.active == OutputProfile::Adaptive
            && !default.exclusive,
        other_programs_audible: other_programs_audible(&default),
        bluetooth_not_native_exclusive: bluetooth.active != OutputProfile::NativeExclusive
            && !bluetooth.exclusive,
        sink_loss_pauses,
        sink_return_resumes,
    }
}

/// `two_hour_soak_passed` is recorded and ignored. A soak on a stable sink does not open the gate.
#[must_use]
pub fn ui_gate_open(scenarios: &ScenarioReport, _two_hour_soak_passed: bool) -> bool {
    scenarios.everyday_passed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyday_scenarios_open_the_gate_with_or_without_the_soak() {
        let report = evaluate_everyday_scenarios();
        assert!(report.everyday_passed());
        assert!(ui_gate_open(&report, false));
        assert!(ui_gate_open(&report, true));
    }

    #[test]
    fn a_passed_soak_alone_leaves_the_gate_closed() {
        let none = ScenarioReport {
            default_sink_without_choice: false,
            other_programs_audible: false,
            bluetooth_not_native_exclusive: false,
            sink_loss_pauses: false,
            sink_return_resumes: false,
        };
        assert!(!ui_gate_open(&none, true));
    }
}
