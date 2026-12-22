// SPDX-License-Identifier: GPL-3.0-or-later
//! Removes real outputs of a sound server while music plays.
//!
//! Ignored by default, because it needs a server it may break. Run it with
//! `scripts/test-output-loss.sh`, which starts a private one.

use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use player_core::{PlaybackState, TrackId};
use player_engine_gst::{Event, EventKind, Media, Output, Player, PlayerSnapshot};

const WAIT: Duration = Duration::from_secs(8);

fn shell(command: &str) {
    let status = Command::new("sh").args(["-c", command]).status().unwrap();
    assert!(status.success(), "{command}");
}

fn unplug() {
    shell("pactl unload-module $(pactl list short modules | grep sink_name=usb | cut -f1)");
}

fn plug_in() {
    shell("pactl load-module module-null-sink sink_name=usb sink_properties=device.description=USB >/dev/null");
}

fn silence(path: &Path, seconds: u32) {
    let status = Command::new("gst-launch-1.0")
        .args([
            "-q",
            "audiotestsrc",
            "wave=silence",
            "samplesperbuffer=4410",
        ])
        .arg(format!("num-buffers={}", seconds * 10))
        .args(["!", "audio/x-raw,rate=44100,channels=2", "!", "wavenc", "!"])
        .args(["filesink", &format!("location={}", path.display())])
        .status()
        .unwrap();
    assert!(status.success());
}

// The failure names the line of the caller, not this one.
#[track_caller]
fn next_event(events: &Receiver<Event>) -> EventKind {
    events.recv_timeout(WAIT).expect("an event").kind
}

#[track_caller]
fn wait_until(player: &Player, what: &str, check: impl Fn(&PlayerSnapshot) -> bool) {
    let begin = Instant::now();
    while !check(&player.snapshot()) {
        assert!(begin.elapsed() < WAIT, "{what}: {:?}", player.snapshot());
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "needs scripts/test-output-loss.sh"]
fn lost_outputs_pause_and_never_skip_a_track() {
    assert_eq!(
        std::env::var("PRIVATE_AUDIO").as_deref(),
        Ok("inner"),
        "refusing to touch the real sound server"
    );
    let file = std::env::temp_dir().join(format!("silence-{}.wav", std::process::id()));
    silence(&file, 60);
    let media = |id: &str| Media::from_path(TrackId::new(id), &file).unwrap();
    let (sender, events) = channel();
    let player = Player::new(Output::System, sender).unwrap();
    player.play(media("a"), Some(media("b"))).unwrap();
    assert!(matches!(next_event(&events), EventKind::Started { .. }));
    wait_until(&player, "plays on USB", |s| {
        s.output.as_deref() == Some("USB") && s.position.get() > 300_000_000
    });

    // Unplugged: pause, and stay paused on the speakers.
    unplug();
    assert_eq!(
        next_event(&events),
        EventKind::OutputLost {
            output: "USB".into()
        }
    );
    let held = player.snapshot();
    assert_eq!(held.state, PlaybackState::Paused);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(player.snapshot().position, held.position);

    // Plugged in again: go on from the same place.
    plug_in();
    assert_eq!(next_event(&events), EventKind::OutputReturned);
    wait_until(&player, "goes on", |s| s.position > held.position);
    assert_eq!(player.snapshot().state, PlaybackState::Playing);

    // Unplugged, and the user presses play: use the speakers.
    unplug();
    assert!(matches!(next_event(&events), EventKind::OutputLost { .. }));
    let held = player.snapshot().position;
    player.resume().unwrap();
    wait_until(&player, "plays on speakers", |s| {
        s.output.as_deref() == Some("Speakers") && s.position > held
    });

    // The server itself dies: the track is not to blame.
    shell("kill $(cat $XDG_RUNTIME_DIR/pulse.pid)");
    match next_event(&events) {
        EventKind::OutputLost { .. } => {}
        other => panic!("unexpected {other:?}"),
    }
    let held = player.snapshot();
    assert_eq!(held.state, PlaybackState::Paused);
    shell("pipewire-pulse >/dev/null 2>&1 & until pactl info >/dev/null 2>&1; do sleep 0.05; done");
    player.resume().unwrap();
    wait_until(&player, "plays after the restart", |s| {
        s.state == PlaybackState::Playing && s.position > held.position
    });
    assert!(
        events.try_recv().is_err(),
        "the same track was announced twice"
    );
    drop(player);
    std::fs::remove_file(&file).unwrap();
}
