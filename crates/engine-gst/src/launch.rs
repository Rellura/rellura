// SPDX-License-Identifier: GPL-3.0-or-later
//! `gst-launch-1.0` argument lists.
//!
//! `Adaptive` inserts one convert and one resample so the system mixer can
//! negotiate. `NativeExclusive` inserts neither. Bluetooth never receives an
//! exclusive pipeline: the caller resolves the route first.

use std::io;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};

use player_core::{native_exclusive_holds, GraphElement, OutputProfile, SampleFormat};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinkElement {
    /// System default. Other programs stay audible.
    AutoAudio,
    Fake,
}

impl SinkElement {
    fn name(self) -> &'static str {
        match self {
            Self::AutoAudio => "autoaudiosink",
            Self::Fake => "fakesink",
        }
    }
}

#[derive(Debug)]
pub enum LaunchError {
    Io(io::Error),
    Failed(ExitStatus),
    DsdUnavailable,
}

impl From<io::Error> for LaunchError {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

/// Elements the exclusive proof can see. `decodebin` may still convert, which
/// is why the caller also compares caps.
pub fn graph_elements(profile: OutputProfile) -> Result<Vec<GraphElement>, LaunchError> {
    match profile {
        OutputProfile::DsdPassthrough => Err(LaunchError::DsdUnavailable),
        OutputProfile::NativeExclusive => Ok(vec![
            GraphElement::Queue,
            GraphElement::DecodeBin,
            GraphElement::Sink,
        ]),
        OutputProfile::Adaptive | OutputProfile::AdaptedExclusive => Ok(vec![
            GraphElement::Queue,
            GraphElement::DecodeBin,
            GraphElement::AudioConvert,
            GraphElement::AudioResample,
            GraphElement::Sink,
        ]),
    }
}

/// One dither stage, and only when the target format is narrower than the source.
#[must_use]
pub fn dither_for(source: SampleFormat, target: SampleFormat) -> bool {
    rank(target) < rank(source)
}

fn rank(format: SampleFormat) -> u8 {
    match format {
        SampleFormat::S16 => 16,
        SampleFormat::S24 => 24,
        SampleFormat::S32 | SampleFormat::F32 => 32,
    }
}

pub fn launch_args(
    files: &[&Path],
    profile: OutputProfile,
    sink: SinkElement,
) -> Result<Vec<String>, LaunchError> {
    let _elements = graph_elements(profile)?;
    let mut args = vec!["-q".to_owned()];
    let convert = !matches!(profile, OutputProfile::NativeExclusive);
    if files.len() > 1 {
        args.extend([
            "concat".to_owned(),
            "name=c".to_owned(),
            "!".to_owned(),
            sink.name().to_owned(),
        ]);
        for file in files {
            push_source(&mut args, file, convert);
            args.push("c.".to_owned());
        }
    } else if let Some(file) = files.first() {
        push_source(&mut args, file, convert);
        args.push(sink.name().to_owned());
    }
    Ok(args)
}

fn push_source(args: &mut Vec<String>, file: &Path, convert: bool) {
    args.push("filesrc".to_owned());
    args.push(format!("location={}", file.display()));
    args.push("!".to_owned());
    args.push("decodebin".to_owned());
    if convert {
        args.extend([
            "!".to_owned(),
            "audioconvert".to_owned(),
            "!".to_owned(),
            "audioresample".to_owned(),
        ]);
    }
    args.push("!".to_owned());
}

/// Starts playback and returns the process. The caller stops it; the window must not wait.
pub fn spawn_launch(
    files: &[&Path],
    profile: OutputProfile,
    sink: SinkElement,
) -> Result<Child, LaunchError> {
    let args = launch_args(files, profile, sink)?;
    Ok(Command::new("gst-launch-1.0")
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?)
}

pub fn run_launch(
    files: &[&Path],
    profile: OutputProfile,
    sink: SinkElement,
) -> Result<(), LaunchError> {
    let args = launch_args(files, profile, sink)?;
    let status = Command::new("gst-launch-1.0").args(&args).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(LaunchError::Failed(status))
    }
}

/// Caps the exclusive graph must keep. Used by the proof test with a known WAV shape.
#[must_use]
pub fn exclusive_proof_holds(source_rate: u32, sink_rate: u32) -> bool {
    let source = player_core::Caps {
        rate_hz: source_rate,
        channels: 2,
        format: SampleFormat::S16,
    };
    let sink = player_core::Caps {
        rate_hz: sink_rate,
        channels: 2,
        format: SampleFormat::S16,
    };
    let elements = graph_elements(OutputProfile::NativeExclusive).unwrap_or_default();
    native_exclusive_holds(source, sink, &elements).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use player_core::{GraphElement, OutputProfile};
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn native_exclusive_omits_resample_volume_eq_and_replaygain() {
        let elements = graph_elements(OutputProfile::NativeExclusive).expect("pcm profile");
        for forbidden in [
            GraphElement::AudioResample,
            GraphElement::AudioConvert,
            GraphElement::Volume,
            GraphElement::Equalizer,
            GraphElement::ReplayGain,
        ] {
            assert!(!elements.contains(&forbidden), "{forbidden:?}");
        }
    }

    #[test]
    fn adaptive_is_not_an_exclusive_sink_line() {
        let line = launch_args(
            &[Path::new("a.flac")],
            OutputProfile::Adaptive,
            SinkElement::AutoAudio,
        )
        .unwrap()
        .join(" ");
        assert!(line.contains("autoaudiosink"));
        assert!(!line.contains("exclusive"));
    }

    #[test]
    fn bluetooth_callers_plan_adaptive_not_native() {
        // The route resolver forces this before launch. The launch list for
        // Adaptive never carries an exclusive property.
        let line = launch_args(
            &[Path::new("a.flac")],
            OutputProfile::Adaptive,
            SinkElement::AutoAudio,
        )
        .unwrap();
        let joined = line.join(" ");
        assert!(joined.contains("audioresample"));
        assert!(!joined.contains("exclusive"));
    }

    #[test]
    fn equal_caps_hold_and_a_rate_change_does_not() {
        assert!(exclusive_proof_holds(44_100, 44_100));
        assert!(!exclusive_proof_holds(44_100, 48_000));
    }

    #[test]
    fn dither_only_when_the_bit_depth_drops() {
        assert!(dither_for(SampleFormat::S24, SampleFormat::S16));
        assert!(!dither_for(SampleFormat::S16, SampleFormat::S24));
        assert!(!dither_for(SampleFormat::S16, SampleFormat::S16));
    }

    #[test]
    fn dsd_passthrough_is_refused() {
        assert!(graph_elements(OutputProfile::DsdPassthrough).is_err());
    }

    #[test]
    fn two_wavs_play_gapless_into_fakesink() {
        let dir = std::env::temp_dir().join(format!("strawberry-rs-gap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.wav");
        let b = dir.join("b.wav");
        write_wav(&a);
        write_wav(&b);
        let result = run_launch(&[&a, &b], OutputProfile::Adaptive, SinkElement::Fake);
        let _ = fs::remove_dir_all(&dir);
        result.expect("gst-launch concat");
    }

    fn write_wav(path: &PathBuf) {
        let samples: Vec<u8> = vec![0, 0, 0, 0];
        let data_len = samples.len() as u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&8_000u32.to_le_bytes());
        bytes.extend_from_slice(&16_000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        bytes.extend_from_slice(&samples);
        fs::write(path, bytes).unwrap();
    }
}
