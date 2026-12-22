// SPDX-License-Identifier: GPL-3.0-or-later
//! Proof that `NativeExclusive` did not convert the stream.
//!
//! A missing resampler in the element list is not enough: `decodebin` and the
//! sink can still negotiate different caps. The proof requires equal caps and
//! the absence of the elements that scale or filter samples.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleFormat {
    S16,
    S24,
    S32,
    F32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caps {
    pub rate_hz: u32,
    pub channels: u8,
    pub format: SampleFormat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphElement {
    Queue,
    DecodeBin,
    AudioConvert,
    AudioResample,
    Volume,
    Equalizer,
    ReplayGain,
    Sink,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProofFault {
    CapsDiffer { source: Caps, sink: Caps },
    ForbiddenElement(GraphElement),
}

const FORBIDDEN: [GraphElement; 4] = [
    GraphElement::AudioResample,
    GraphElement::Volume,
    GraphElement::Equalizer,
    GraphElement::ReplayGain,
];

/// `Ok` only when the sink caps are the source caps and none of the
/// sample-shaping elements are in the graph.
pub fn native_exclusive_holds(
    source: Caps,
    sink: Caps,
    elements: &[GraphElement],
) -> Result<(), ProofFault> {
    if let Some(hit) = elements
        .iter()
        .copied()
        .find(|element| FORBIDDEN.contains(element))
    {
        return Err(ProofFault::ForbiddenElement(hit));
    }
    if source != sink {
        return Err(ProofFault::CapsDiffer { source, sink });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cd_caps() -> Caps {
        Caps {
            rate_hz: 44_100,
            channels: 2,
            format: SampleFormat::S16,
        }
    }

    #[test]
    fn equal_caps_and_a_decode_path_hold() {
        let caps = cd_caps();
        let elements = [
            GraphElement::Queue,
            GraphElement::DecodeBin,
            GraphElement::Sink,
        ];
        assert!(native_exclusive_holds(caps, caps, &elements).is_ok());
    }

    #[test]
    fn caps_differ_fails_even_without_a_forbidden_element() {
        let source = cd_caps();
        let sink = Caps {
            rate_hz: 48_000,
            ..source
        };
        let elements = [
            GraphElement::Queue,
            GraphElement::DecodeBin,
            GraphElement::Sink,
        ];
        assert_eq!(
            native_exclusive_holds(source, sink, &elements),
            Err(ProofFault::CapsDiffer { source, sink })
        );
    }

    #[test]
    fn a_resampler_fails_even_when_caps_match() {
        let caps = cd_caps();
        let elements = [
            GraphElement::DecodeBin,
            GraphElement::AudioResample,
            GraphElement::Sink,
        ];
        assert_eq!(
            native_exclusive_holds(caps, caps, &elements),
            Err(ProofFault::ForbiddenElement(GraphElement::AudioResample))
        );
    }

    #[test]
    fn volume_equalizer_and_replaygain_are_forbidden() {
        let caps = cd_caps();
        for element in [
            GraphElement::Volume,
            GraphElement::Equalizer,
            GraphElement::ReplayGain,
        ] {
            assert_eq!(
                native_exclusive_holds(caps, caps, &[element, GraphElement::Sink]),
                Err(ProofFault::ForbiddenElement(element))
            );
        }
    }
}
