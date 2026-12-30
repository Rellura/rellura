// SPDX-License-Identifier: GPL-3.0-or-later
//! Endurance run on a private sound server, see `scripts/soak.sh`.
//!
//! Every track holds the same constant level. The output is recorded while it
//! plays, so any gap, stall, or underrun shows up as a drop towards silence.
//! The sink itself reports no underruns on PipeWire, not even after a stall of
//! three seconds, so the sound is the only reliable witness.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use player_core::TrackId;
use player_engine_gst::{EventKind, Media, Output, Player};

/// The rate of the private server, so nothing is resampled.
const RATE: u32 = 48_000;
/// Half of full scale.
const LEVEL: i16 = 16_384;

#[derive(Debug, Default, Clone, Copy)]
struct Dropouts {
    heard: u64,
    /// Separate drops, and all samples in them.
    count: u64,
    samples: u64,
    /// The level is missing right now. At the end of the last track this is normal.
    open: u64,
}

impl Dropouts {
    fn feed(&mut self, sample: f32) {
        if (sample - 0.5).abs() < 0.01 {
            self.heard += 1;
            if self.open > 0 {
                self.count += 1;
                self.samples += self.open;
                self.open = 0;
            }
        } else if self.heard > 0 {
            self.open += 1;
        }
    }
}

struct Recorder {
    child: Child,
    dropouts: Arc<Mutex<Dropouts>>,
}

impl Recorder {
    fn start() -> std::io::Result<Self> {
        let mut child = Command::new("parec")
            .args(["--device=usb.monitor", "--raw", "--format=float32le"])
            .args([&format!("--rate={RATE}"), "--channels=1"])
            .stdout(Stdio::piped())
            .spawn()?;
        let mut sound = child.stdout.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
        let dropouts = Arc::new(Mutex::new(Dropouts::default()));
        let shared = dropouts.clone();
        std::thread::spawn(move || {
            let mut block = [0u8; 4096];
            while sound.read_exact(&mut block).is_ok() {
                let mut dropouts = shared.lock().unwrap_or_else(PoisonError::into_inner);
                for sample in block.as_chunks::<4>().0 {
                    dropouts.feed(f32::from_le_bytes(*sample));
                }
            }
        });
        Ok(Self { child, dropouts })
    }

    fn so_far(&self) -> Dropouts {
        *self.dropouts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn write_level(path: &Path, seconds: u32) -> std::io::Result<()> {
    let data = RATE * 4 * seconds;
    let mut bytes = Vec::with_capacity(44 + data as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&RATE.to_le_bytes());
    bytes.extend_from_slice(&(RATE * 4).to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for _ in 0..data / 2 {
        bytes.extend_from_slice(&LEVEL.to_le_bytes());
    }
    std::fs::write(path, bytes)
}

/// Removes the file when the run ends, however it ends.
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn run(minutes: u32, seconds: u32) -> Result<bool, Box<dyn std::error::Error>> {
    if std::env::var("PRIVATE_AUDIO").as_deref() != Ok("inner") {
        return Err("a constant level can harm speakers, run scripts/soak.sh instead".into());
    }
    let file = TempFile(std::env::temp_dir().join(format!("soak-{}.wav", std::process::id())));
    write_level(&file.0, seconds)?;
    let tracks = (minutes * 60).div_ceil(seconds).max(2);
    let track = |index: u32| Media::from_path(TrackId::new(index.to_string()), &file.0);

    let recorder = Recorder::start()?;
    let (sender, events) = channel();
    let player = Player::new(Output::System, sender)?;
    let generation = player.play(track(0)?, Some(track(1)?))?;
    let patience = Duration::from_secs(u64::from(seconds) + 30);
    let (mut started, mut gaps, mut problems) = (0u32, 0u32, 0u32);
    let mut begin = Instant::now();
    loop {
        match events.recv_timeout(patience)?.kind {
            EventKind::Started { gapless, .. } => {
                started += 1;
                if started == 1 {
                    begin = Instant::now();
                } else if !gapless {
                    gaps += 1;
                }
                let next = (started < tracks).then(|| track(started));
                player.set_next(generation, next.transpose()?)?;
                if started % 20 == 0 {
                    println!("{started}/{tracks} tracks, {:?}", recorder.so_far());
                }
            }
            EventKind::Finished => break,
            // The name is announced once the player knows it. Any other is a problem.
            EventKind::OutputChanged { output } if output.as_deref() == Some("USB") => {}
            other => {
                println!("{other:?}");
                problems += 1;
            }
        }
    }
    let expected = Duration::from_secs(u64::from(tracks) * u64::from(seconds));
    let drift = begin.elapsed().as_secs_f64() - expected.as_secs_f64();
    let sound = recorder.so_far();
    println!(
        "tracks {started}/{tracks}, dropouts {} ({:.1} ms), late handoffs {gaps}, \
         problems {problems}, clock difference {drift:+.2} s in {} s",
        sound.count,
        sound.samples as f64 * 1000.0 / f64::from(RATE),
        expected.as_secs()
    );
    // Sound cards may be off by a few hundred ppm. A stall is larger than that.
    let allowed = 1.0 + expected.as_secs_f64() * 500e-6;
    Ok(started == tracks
        && sound.heard > 0
        && sound.count == 0
        && gaps == 0
        && problems == 0
        && drift.abs() < allowed)
}

fn main() -> ExitCode {
    let mut numbers = std::env::args().skip(1).map(|arg| arg.parse::<u32>());
    let (Some(Ok(minutes)), Some(Ok(seconds @ 1..=600))) = (numbers.next(), numbers.next()) else {
        eprintln!("usage: soak <minutes> <seconds per track, 1 to 600>");
        return ExitCode::from(2);
    };
    match run(minutes, seconds) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}
