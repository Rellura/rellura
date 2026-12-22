// SPDX-License-Identifier: GPL-3.0-or-later
//! Output profiles.
//!
//! `Adaptive` is the default. It follows the system mixer and stays non-exclusive
//! so another program can still make sound. Bluetooth never keeps `NativeExclusive`.

use std::time::Duration;

use crate::playback::short_class_limit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputProfile {
    #[default]
    Adaptive,
    NativeExclusive,
    AdaptedExclusive,
    DsdPassthrough,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinkClass {
    /// Speakers or an internal card on the short buffer class.
    Internal,
    Bluetooth,
    /// The system default sink. No device has been chosen by the user.
    SystemDefault,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedRoute {
    pub requested: OutputProfile,
    pub active: OutputProfile,
    pub exclusive: bool,
    /// The user asked for `NativeExclusive` and the route moved them to `Adaptive`.
    pub downgraded_from_native: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferClass {
    Short,
    Bluetooth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstSampleBudget {
    /// Applies to [`BufferClass::Short`] only.
    Short { limit: Duration },
    /// The Bluetooth class is measured on its own. The short-class limit does not apply.
    BluetoothMeasured,
}

#[must_use]
pub fn resolve_route(requested: OutputProfile, sink: SinkClass) -> ResolvedRoute {
    let bluetooth_refuses_exclusive =
        sink == SinkClass::Bluetooth && requested != OutputProfile::Adaptive;
    if bluetooth_refuses_exclusive {
        return ResolvedRoute {
            requested,
            active: OutputProfile::Adaptive,
            exclusive: false,
            downgraded_from_native: requested == OutputProfile::NativeExclusive,
        };
    }
    let exclusive = matches!(
        requested,
        OutputProfile::NativeExclusive
            | OutputProfile::AdaptedExclusive
            | OutputProfile::DsdPassthrough
    );
    ResolvedRoute {
        requested,
        active: requested,
        exclusive,
        downgraded_from_native: false,
    }
}

#[must_use]
pub fn other_programs_audible(route: &ResolvedRoute) -> bool {
    !route.exclusive
}

#[must_use]
pub fn first_sample_budget(class: BufferClass) -> FirstSampleBudget {
    match class {
        BufferClass::Short => FirstSampleBudget::Short {
            limit: short_class_limit(),
        },
        BufferClass::Bluetooth => FirstSampleBudget::BluetoothMeasured,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_adaptive_on_the_system_sink_and_not_exclusive() {
        let route = resolve_route(OutputProfile::Adaptive, SinkClass::SystemDefault);
        assert_eq!(route.active, OutputProfile::Adaptive);
        assert!(!route.exclusive);
        assert!(other_programs_audible(&route));
        assert!(!route.downgraded_from_native);
    }

    #[test]
    fn bluetooth_never_selects_native_exclusive() {
        let route = resolve_route(OutputProfile::NativeExclusive, SinkClass::Bluetooth);
        assert_ne!(route.active, OutputProfile::NativeExclusive);
        assert_eq!(route.active, OutputProfile::Adaptive);
        assert!(!route.exclusive);
        assert!(route.downgraded_from_native);
    }

    #[test]
    fn bluetooth_also_refuses_adapted_exclusive() {
        let route = resolve_route(OutputProfile::AdaptedExclusive, SinkClass::Bluetooth);
        assert_eq!(route.active, OutputProfile::Adaptive);
        assert!(!route.exclusive);
        assert!(!route.downgraded_from_native);
    }

    #[test]
    fn internal_card_keeps_a_requested_native_exclusive_profile() {
        let route = resolve_route(OutputProfile::NativeExclusive, SinkClass::Internal);
        assert_eq!(route.active, OutputProfile::NativeExclusive);
        assert!(route.exclusive);
        assert!(!other_programs_audible(&route));
    }

    #[test]
    fn short_buffer_budget_is_150ms_and_bluetooth_is_a_separate_measurement() {
        match first_sample_budget(BufferClass::Short) {
            FirstSampleBudget::Short { limit } => assert_eq!(limit, Duration::from_millis(150)),
            FirstSampleBudget::BluetoothMeasured => {
                panic!("short class must carry the 150 ms target")
            }
        }
        assert_eq!(
            first_sample_budget(BufferClass::Bluetooth),
            FirstSampleBudget::BluetoothMeasured
        );
    }
}
