// SPDX-License-Identifier: GPL-3.0-or-later
//! Real pipelines. Samples are captured into a file and compared, so a gap or a
//! lost sample at a track boundary fails the test.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use player_core::{Nanoseconds, PlaybackState, TrackId};
use player_engine_gst::{Event, EventKind, Media, Output, Player, Problem};

const WAIT: Duration = Duration::from_secs(10);

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("player-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Mono 16-bit samples that count up, so every sample is distinguishable from its neighbour.
fn ramp(first: i16, count: usize) -> Vec<u8> {
    (0..count)
        .flat_map(|i| first.wrapping_add(i as i16).to_le_bytes())
        .collect()
}

fn write_wav(path: &Path, rate: u32, data: &[u8]) {
    let mut bytes = Vec::with_capacity(44 + data.len());
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(data);
    fs::write(path, bytes).unwrap();
}

fn media(path: &Path) -> Media {
    let id = path.file_name().unwrap().to_string_lossy();
    Media::from_path(TrackId::new(id), path).unwrap()
}

/// Writes samples as fast as they decode.
fn capture(path: &Path) -> Output {
    Output::Description(format!(
        "filesink sync=false buffer-mode=unbuffered location={}",
        path.display()
    ))
}

/// Writes samples in real time, so a follower can reliably be named in time.
fn clocked_capture(path: &Path) -> Output {
    Output::Description(format!(
        "filesink sync=true buffer-mode=unbuffered location={}",
        path.display()
    ))
}

/// Discards samples in real time, like a sound card.
fn clocked() -> Output {
    Output::Description("fakesink sync=true".to_owned())
}

fn next_event(events: &Receiver<Event>) -> EventKind {
    events.recv_timeout(WAIT).expect("an event").kind
}

fn started(id: &str, gapless: bool) -> EventKind {
    EventKind::Started {
        id: TrackId::new(id),
        gapless,
    }
}

fn wait_until(player: &Player, what: &str, check: impl Fn(&Player) -> bool) {
    let begin = Instant::now();
    while !check(player) {
        assert!(
            begin.elapsed() < WAIT,
            "timeout: {what}: {:?}",
            player.snapshot()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn millis(value: i64) -> Nanoseconds {
    Nanoseconds::from_nanos(value * 1_000_000)
}

#[test]
fn same_rate_tracks_join_without_losing_or_adding_a_sample() {
    let dir = Dir::new("join");
    let (a, b, c) = (dir.path("a.wav"), dir.path("b.wav"), dir.path("c.wav"));
    // Why 130,011: GStreamer reads ahead. A track under about two seconds is read
    // completely before it is heard, so its follower always comes too late.
    let parts = [ramp(1, 44_100), ramp(9_000, 130_011), ramp(-20_000, 44_100)];
    write_wav(&a, 44_100, &parts[0]);
    write_wav(&b, 44_100, &parts[1]);
    write_wav(&c, 44_100, &parts[2]);
    let out = dir.path("out.raw");
    let (sender, events) = channel();
    let player = Player::new(clocked_capture(&out), sender).unwrap();

    let generation = player.play(media(&a), Some(media(&b))).unwrap();
    assert_eq!(next_event(&events), started("a.wav", false));
    assert_eq!(next_event(&events), started("b.wav", true));
    player.set_next(generation, Some(media(&c))).unwrap();
    assert_eq!(next_event(&events), started("c.wav", true));
    assert_eq!(next_event(&events), EventKind::Finished);
    drop(player);

    let written = fs::read(&out).unwrap();
    assert!(written == parts.concat(), "samples differ");
}

#[test]
fn two_tracks_are_one_unbroken_run_of_samples() {
    let dir = Dir::new("pair");
    let (a, b) = (dir.path("a.wav"), dir.path("b.wav"));
    let parts = [ramp(1, 44_100), ramp(9_000, 30_011)];
    write_wav(&a, 44_100, &parts[0]);
    write_wav(&b, 44_100, &parts[1]);
    let out = dir.path("out.raw");
    let (sender, events) = channel();
    let player = Player::new(capture(&out), sender).unwrap();
    player.play(media(&a), Some(media(&b))).unwrap();
    assert_eq!(next_event(&events), started("a.wav", false));
    assert_eq!(next_event(&events), started("b.wav", true));
    assert_eq!(next_event(&events), EventKind::Finished);
    drop(player);
    assert!(
        fs::read(&out).unwrap() == parts.concat(),
        "samples differ at the join"
    );
}

#[test]
fn a_rate_change_keeps_every_sample_of_both_tracks() {
    let dir = Dir::new("rate");
    let (a, b) = (dir.path("a.wav"), dir.path("b.wav"));
    let parts = [ramp(1, 22_050), ramp(500, 48_000)];
    write_wav(&a, 44_100, &parts[0]);
    write_wav(&b, 96_000, &parts[1]);
    let out = dir.path("out.raw");
    let (sender, events) = channel();
    let player = Player::new(capture(&out), sender).unwrap();
    player.play(media(&a), Some(media(&b))).unwrap();
    assert_eq!(next_event(&events), started("a.wav", false));
    assert_eq!(next_event(&events), started("b.wav", true));
    assert_eq!(next_event(&events), EventKind::Finished);
    drop(player);
    assert!(fs::read(&out).unwrap() == parts.concat(), "samples differ");
}

#[test]
fn very_short_tracks_start_in_order() {
    let dir = Dir::new("short");
    let (a, b) = (dir.path("a.wav"), dir.path("b.wav"));
    write_wav(&a, 44_100, &ramp(1, 40));
    write_wav(&b, 44_100, &ramp(1, 40));
    let (sender, events) = channel();
    let player = Player::new(clocked(), sender).unwrap();
    player.play(media(&a), Some(media(&b))).unwrap();
    assert_eq!(next_event(&events), started("a.wav", false));
    assert!(matches!(next_event(&events), EventKind::Started { id, .. } if id.as_str() == "b.wav"));
    assert_eq!(next_event(&events), EventKind::Finished);
    assert_eq!(player.snapshot().state, PlaybackState::Idle);
}

#[test]
fn pause_holds_the_position_and_resume_continues_from_it() {
    let dir = Dir::new("pause");
    let a = dir.path("a.wav");
    write_wav(&a, 44_100, &ramp(1, 44_100 * 5));
    let (sender, events) = channel();
    let player = Player::new(clocked(), sender).unwrap();
    player.play(media(&a), None).unwrap();
    assert_eq!(next_event(&events), started("a.wav", false));
    wait_until(&player, "position moves", |p| {
        p.snapshot().position > millis(200)
    });
    player.pause().unwrap();
    wait_until(&player, "paused", |p| {
        p.snapshot().state == PlaybackState::Paused
    });
    let held = player.snapshot().position;
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(player.snapshot().position, held);
    player.resume().unwrap();
    wait_until(&player, "moves again", |p| p.snapshot().position > held);
    assert!(player.snapshot().position < millis(held.get() / 1_000_000 + 250));
    assert_eq!(player.snapshot().length, millis(5_000));
}

#[test]
fn a_stopped_track_does_not_keep_its_position() {
    let dir = Dir::new("stop");
    let a = dir.path("a.wav");
    write_wav(&a, 44_100, &ramp(1, 200_000));
    let (sender, _events) = channel();
    let player = Player::new(clocked(), sender).unwrap();
    player.play(media(&a), None).unwrap();
    wait_until(&player, "plays", |p| p.snapshot().position > millis(200));
    player.stop().unwrap();
    wait_until(&player, "stops", |p| {
        p.snapshot().state == PlaybackState::Empty && p.snapshot().position == millis(0)
    });
}

#[test]
fn seek_moves_forward_and_back_even_after_the_next_track_was_handed_over() {
    let dir = Dir::new("seek");
    let (a, b) = (dir.path("a.wav"), dir.path("b.wav"));
    write_wav(&a, 44_100, &ramp(1, 44_100 * 3));
    write_wav(&b, 44_100, &ramp(1, 44_100));
    let (sender, events) = channel();
    let player = Player::new(clocked(), sender).unwrap();
    player.play(media(&a), Some(media(&b))).unwrap();
    assert_eq!(next_event(&events), started("a.wav", false));
    player.seek(millis(2_500)).unwrap();
    wait_until(&player, "near the end", |p| {
        p.snapshot().position > millis(2_600)
    });
    player.seek(millis(1_000)).unwrap();
    wait_until(&player, "back", |p| {
        let position = p.snapshot().position;
        position > millis(1_050) && position < millis(1_500)
    });
    player.seek(millis(2_800)).unwrap();
    // So close to the end the seek can meet the handover. Then there is a gap,
    // but the next track is never lost.
    assert!(matches!(next_event(&events), EventKind::Started { id, .. } if id.as_str() == "b.wav"));
    assert_eq!(next_event(&events), EventKind::Finished);
}

/// Dragging the seek bar: near the end, and back while the next track is just
/// being handed over. The pause between the two sweeps over that moment.
#[test]
fn seeking_back_during_the_handover_never_ends_the_track() {
    let dir = Dir::new("drag");
    let (a, b) = (dir.path("a.wav"), dir.path("b.wav"));
    write_wav(&a, 44_100, &ramp(1, 44_100 * 3));
    write_wav(&b, 44_100, &ramp(1, 44_100));
    let (sender, events) = channel();
    let player = Player::new(clocked(), sender).unwrap();
    for step in 0..60 {
        player.play(media(&a), Some(media(&b))).unwrap();
        assert_eq!(next_event(&events), started("a.wav", false));
        player.seek(millis(2_500)).unwrap();
        std::thread::sleep(Duration::from_micros(step * 250));
        player.seek(millis(1_000)).unwrap();
        wait_until(&player, &format!("back, step {step}"), |p| {
            let position = p.snapshot().position;
            position > millis(1_020) && position < millis(1_500)
        });
        assert!(events.try_recv().is_err(), "step {step}");
    }
}

#[test]
fn a_broken_file_reports_a_readable_error_and_the_player_survives() {
    let dir = Dir::new("broken");
    let (bad, good) = (dir.path("bad.flac"), dir.path("good.wav"));
    fs::write(&bad, b"this is not audio at all, only text").unwrap();
    write_wav(&good, 44_100, &ramp(1, 4_410));
    let (sender, events) = channel();
    let player = Player::new(clocked(), sender).unwrap();
    player.play(media(&bad), None).unwrap();
    match next_event(&events) {
        EventKind::Failed {
            id,
            problem: Problem::Other(message),
        } => {
            assert_eq!(id.as_str(), "bad.flac");
            assert!(!message.trim().is_empty());
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(player.snapshot().state, PlaybackState::Error);
    player.play(media(&good), None).unwrap();
    assert_eq!(next_event(&events), started("good.wav", false));
    assert_eq!(next_event(&events), EventKind::Finished);
}

/// Plays a one-second track in real time and returns every byte that reached the sink.
fn play_with_bad_follower(dir: &Dir, follower: &Path) -> (Vec<u8>, Vec<u8>) {
    let a = dir.path("a.wav");
    let samples = ramp(1, 44_100);
    write_wav(&a, 44_100, &samples);
    let out = dir.path("out.raw");
    let sink = format!(
        "filesink sync=true buffer-mode=unbuffered location={}",
        out.display()
    );
    let (sender, events) = channel();
    let player = Player::new(Output::Description(sink), sender).unwrap();
    player.play(media(&a), Some(media(follower))).unwrap();
    // The follower can fail before or after the first track reaches the sink.
    let mut first_two = [next_event(&events), next_event(&events)];
    first_two.sort_by_key(|kind| !matches!(kind, EventKind::Started { .. }));
    assert_eq!(first_two[0], started("a.wav", false));
    assert!(matches!(first_two[1], EventKind::NextFailed { .. }));
    assert_eq!(next_event(&events), EventKind::Finished);
    drop(player);
    (fs::read(&out).unwrap(), samples)
}

#[test]
fn a_missing_next_file_does_not_cut_the_current_track() {
    let dir = Dir::new("missing");
    let (heard, samples) = play_with_bad_follower(&dir, &dir.path("gone.wav"));
    assert!(heard.ends_with(&samples[samples.len() / 2..]), "cut short");
}

#[test]
fn a_corrupt_next_file_does_not_cut_the_current_track() {
    let dir = Dir::new("corrupt");
    let bad = dir.path("bad.flac");
    fs::write(&bad, b"this is not audio at all, only text").unwrap();
    let (heard, samples) = play_with_bad_follower(&dir, &bad);
    assert!(heard == samples, "samples differ");
}

#[test]
fn a_next_track_removed_in_the_last_second_does_not_play() {
    let dir = Dir::new("late");
    let (a, b, c) = (dir.path("a.wav"), dir.path("b.wav"), dir.path("c.wav"));
    write_wav(&a, 44_100, &ramp(1, 44_100));
    write_wav(&b, 44_100, &ramp(1, 44_100));
    write_wav(&c, 44_100, &ramp(1, 4_410));
    let (sender, events) = channel();
    let player = Player::new(clocked(), sender).unwrap();
    let generation = player.play(media(&a), Some(media(&b))).unwrap();
    assert_eq!(next_event(&events), started("a.wav", false));
    wait_until(&player, "last part", |p| {
        p.snapshot().position > millis(700)
    });
    player.set_next(generation, Some(media(&c))).unwrap();
    assert!(matches!(next_event(&events), EventKind::Started { id, .. } if id.as_str() == "c.wav"));
    assert_eq!(next_event(&events), EventKind::Finished);
}

#[test]
fn events_of_a_replaced_track_carry_the_old_generation() {
    let dir = Dir::new("generation");
    let (a, b) = (dir.path("a.wav"), dir.path("b.wav"));
    write_wav(&a, 44_100, &ramp(1, 44_100 * 5));
    write_wav(&b, 44_100, &ramp(1, 4_410));
    let (sender, events) = channel();
    let player = Player::new(clocked(), sender).unwrap();
    let first = player.play(media(&a), None).unwrap();
    let second = player.play(media(&b), None).unwrap();
    assert!(second > first);
    let current: Vec<EventKind> = std::iter::from_fn(|| events.recv_timeout(WAIT).ok())
        .filter(|event| event.generation == second)
        .map(|event| event.kind)
        .take(2)
        .collect();
    assert_eq!(current, [started("b.wav", false), EventKind::Finished]);
}

/// One melody of quarter notes, half a second each.
fn write_midi(path: &Path, notes: &[u8]) {
    let mut track = Vec::new();
    for note in notes {
        // On at once, off after 480 ticks.
        track.extend_from_slice(&[0, 0x90, *note, 100, 0x83, 0x60, 0x80, *note, 0]);
    }
    track.extend_from_slice(&[0, 0xff, 0x2f, 0]);
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
    bytes.extend_from_slice(&(track.len() as u32).to_be_bytes());
    bytes.extend_from_slice(&track);
    fs::write(path, bytes).unwrap();
}

#[test]
#[ignore = "needs the FluidSynth plugin of GStreamer and a sound font"]
fn midi_is_heard_seeks_and_hands_over() {
    let dir = Dir::new("midi");
    let (a, b) = (dir.path("a.mid"), dir.path("b.mid"));
    write_midi(&a, &[60, 62, 64, 65, 67, 69, 71, 72, 71, 69]);
    write_midi(&b, &[72, 71, 69, 67]);
    let out = dir.path("out.raw");
    let (sender, events) = channel();
    let player = Player::new(clocked_capture(&out), sender).unwrap();
    player.play(media(&a), Some(media(&b))).unwrap();
    assert_eq!(next_event(&events), started("a.mid", false));
    wait_until(&player, "the length", |p| {
        p.snapshot().length > millis(4_900)
    });
    player.seek(millis(3_000)).unwrap();
    wait_until(&player, "the seek", |p| {
        let position = p.snapshot().position;
        position > millis(3_000) && position < millis(3_600)
    });
    assert_eq!(next_event(&events), started("b.mid", true));
    assert_eq!(next_event(&events), EventKind::Finished);
    drop(player);
    let heard = fs::read(&out).unwrap();
    assert!(heard.iter().any(|byte| *byte != 0), "only silence");
}

#[test]
#[ignore = "needs a system without the FluidSynth plugin of GStreamer"]
fn midi_without_the_plugin_names_what_is_missing() {
    let dir = Dir::new("no-midi");
    let a = dir.path("a.mid");
    write_midi(&a, &[60]);
    let (sender, events) = channel();
    let player = Player::new(clocked(), sender).unwrap();
    player.play(media(&a), None).unwrap();
    match next_event(&events) {
        EventKind::Failed {
            problem: Problem::MissingDecoder(name),
            ..
        } => assert!(name.contains("midi"), "{name}"),
        other => panic!("unexpected {other:?}"),
    }
}
