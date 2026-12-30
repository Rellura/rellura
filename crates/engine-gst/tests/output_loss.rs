// SPDX-License-Identifier: GPL-3.0-or-later
//! Removes real outputs of a sound server while music plays.
//!
//! Ignored by default, because it needs a server it may break. Run it with
//! `scripts/test-output-loss.sh`, which starts a private one.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gstreamer as gst;
use player_core::{PlaybackState, TrackId};
use player_engine_gst::{Event, EventKind, Media, Output, Player, PlayerSnapshot};

const WAIT: Duration = Duration::from_secs(8);

fn shell(command: &str) {
    let status = Command::new("sh").args(["-c", command]).status().unwrap();
    assert!(status.success(), "{command}");
}

/// The server can accept a move and leave the stream where it was, so this looks and
/// asks again.
fn move_stream_to_speakers() {
    shell(
        "speakers=$(pactl list short sinks | awk '$2 == \"speakers\" { print $1 }')
         for _ in $(seq 50); do
           pactl move-sink-input $(pactl list short sink-inputs | head -1 | cut -f1) speakers
           sleep 0.1
           [ \"$(pactl list short sink-inputs | head -1 | cut -f2)\" = \"$speakers\" ] && exit 0
           echo moving again
         done
         exit 1",
    );
}

fn unplug() {
    shell("pactl unload-module $(pactl list short modules | grep sink_name=usb | cut -f1)");
}

fn plug_in() {
    shell("pactl load-module module-null-sink sink_name=usb \"sink_properties=device.description=USB device.bus=usb\" >/dev/null");
}

/// Whether USB is chosen in the player while the speakers are the default of the
/// system. Every test runs once with this and once without.
fn chosen() -> bool {
    std::env::var_os("CHOSEN_OUTPUT").is_some()
}

/// A player that plays on USB.
fn player_on_usb() -> (Player, Receiver<Event>) {
    let (sender, events) = channel();
    let player = Player::new(Output::System, sender).unwrap();
    if chosen() {
        shell("pactl set-default-sink speakers");
        choose(&player, "usb");
        wait_for_name(&events, Some("USB"));
    }
    (player, events)
}

#[track_caller]
fn choose(player: &Player, key: &str) {
    let begin = Instant::now();
    while !player.outputs().iter().any(|output| output.key == key) {
        assert!(begin.elapsed() < WAIT, "{key}: {:?}", player.outputs());
        std::thread::sleep(Duration::from_millis(10));
    }
    player.choose_output(Some(key.to_owned())).unwrap();
}

struct Song(PathBuf);

impl Song {
    /// A steady square wave, so every sample that reaches an output is loud.
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("{name}-{}.wav", std::process::id()));
        let status = Command::new("gst-launch-1.0")
            .args(["-q", "audiotestsrc", "wave=square", "samplesperbuffer=4800"])
            .args(["num-buffers=600", "!", "audio/x-raw,rate=48000,channels=2"])
            .args(["!", "wavenc", "!", "filesink"])
            .arg(format!("location={}", path.display()))
            .status()
            .unwrap();
        assert!(status.success());
        Self(path)
    }

    fn media(&self, id: &str) -> Media {
        Media::from_path(TrackId::new(id), &self.0).unwrap()
    }
}

impl Drop for Song {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Counts the loud samples that an output plays.
struct Listener {
    child: Child,
    loud: Arc<AtomicU64>,
}

impl Listener {
    fn on(output: &str) -> Self {
        let mut child = Command::new("parec")
            .arg(format!("--device={output}.monitor"))
            .args(["--raw", "--format=float32le", "--rate=48000"])
            .args(["--channels=1", "--latency-msec=10"])
            // Otherwise the server moves the recorder to the returned device as well.
            .arg("--property=node.dont-move=true")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut sound = child.stdout.take().unwrap();
        let loud = Arc::new(AtomicU64::new(0));
        let shared = loud.clone();
        std::thread::spawn(move || {
            let mut sample = [0u8; 4];
            let mut sound = std::io::BufReader::with_capacity(960, &mut sound);
            while sound.read_exact(&mut sample).is_ok() {
                if f32::from_le_bytes(sample).abs() > 0.01 {
                    shared.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
        Self { child, loud }
    }

    fn loud(&self) -> u64 {
        self.loud.load(Ordering::Relaxed)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The next event about the music. Names of outputs have a test of their own.
// The failure names the line of the caller, not this one.
#[track_caller]
fn next_event(events: &Receiver<Event>) -> EventKind {
    loop {
        let kind = events.recv_timeout(WAIT).expect("an event").kind;
        if !matches!(kind, EventKind::OutputChanged { .. }) {
            return kind;
        }
    }
}

/// Waits until this output, or none, is announced.
#[track_caller]
fn wait_for_name(events: &Receiver<Event>, name: Option<&str>) {
    let begin = Instant::now();
    loop {
        let left = WAIT.saturating_sub(begin.elapsed());
        let kind = events.recv_timeout(left).expect("the new name").kind;
        if matches!(&kind, EventKind::OutputChanged { output } if output.as_deref() == name) {
            return;
        }
        println!("skipped {kind:?}");
    }
}

#[track_caller]
fn wait_until(player: &Player, what: &str, check: impl Fn(&PlayerSnapshot) -> bool) {
    let begin = Instant::now();
    while !check(&player.snapshot()) {
        assert!(begin.elapsed() < WAIT, "{what}: {:?}", player.snapshot());
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn only_on_a_private_server() {
    assert_eq!(
        std::env::var("PRIVATE_AUDIO").as_deref(),
        Ok("inner"),
        "refusing to touch the real sound server"
    );
}

#[test]
#[ignore = "needs scripts/test-output-loss.sh"]
fn lost_outputs_pause_and_never_skip_a_track() {
    only_on_a_private_server();
    let song = Song::new("loss");
    let (player, events) = player_on_usb();
    player.play(song.media("a"), Some(song.media("b"))).unwrap();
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
        events
            .try_iter()
            .all(|event| matches!(event.kind, EventKind::OutputChanged { .. })),
        "the same track was announced twice"
    );
}

/// Plays on USB, unplugs it, and has the stream wait on the speakers.
fn wait_on_speakers(player: &Player, events: &Receiver<Event>, song: &Song) {
    player.play(song.media("a"), None).unwrap();
    assert!(matches!(next_event(events), EventKind::Started { .. }));
    wait_until(player, "plays on USB", |s| {
        s.output.as_deref() == Some("USB") && s.position.get() > 300_000_000
    });
    unplug();
    assert!(matches!(next_event(events), EventKind::OutputLost { .. }));
    std::thread::sleep(Duration::from_millis(700));
}

/// Tells the server to keep the open stream on the speakers, whatever the default is.
fn pin_to_speakers() {
    shell(
        "id=$(pactl list sink-inputs | sed -n 's/.*object.id = \"\\(.*\\)\"/\\1/p' | head -1)
         test -n \"$id\" && pw-metadata \"$id\" target.object speakers >/dev/null",
    );
}

#[test]
#[ignore = "needs scripts/test-output-loss.sh"]
fn returning_headphones_are_never_heard_on_the_speakers() {
    only_on_a_private_server();
    let song = Song::new("return");
    let (player, events) = player_on_usb();
    let speakers = Listener::on("speakers");
    for round in 1..=3 {
        wait_on_speakers(&player, &events, &song);
        let (before, held) = (speakers.loud(), player.snapshot().position);
        plug_in();
        assert_eq!(next_event(&events), EventKind::OutputReturned);
        wait_until(&player, "goes on", |s| s.position > held);
        let usb = Listener::on("usb");
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(speakers.loud(), before, "heard in round {round}");
        assert!(usb.loud() > 0, "nothing on USB in round {round}");
    }
}

#[test]
#[ignore = "needs scripts/test-output-loss.sh"]
fn a_stream_that_is_kept_on_the_speakers_stays_silent() {
    only_on_a_private_server();
    let song = Song::new("pinned");
    let (player, events) = player_on_usb();
    let speakers = Listener::on("speakers");
    wait_on_speakers(&player, &events, &song);
    pin_to_speakers();
    let (before, held) = (speakers.loud(), player.snapshot().position);
    let begin = Instant::now();
    plug_in();
    let event = next_event(&events);
    println!("{event:?} after {:?}", begin.elapsed());
    assert!(begin.elapsed() > Duration::from_secs(2), "was not pinned");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(speakers.loud(), before);
    if event == EventKind::OutputReturned {
        wait_until(&player, "goes on", |s| s.position > held);
        return;
    }
    // The server also puts a new stream on the speakers. Only the user starts it there.
    assert!(matches!(event, EventKind::OutputElsewhere { .. }));
    assert_eq!(player.snapshot().state, PlaybackState::Paused);
    assert_eq!(player.snapshot().position, held);
    player.resume().unwrap();
    wait_until(&player, "plays on request", |s| s.position > held);
}

/// Headphones that are switched off can stay listed after the server moved on.
#[test]
#[ignore = "needs scripts/test-output-loss.sh"]
fn it_pauses_when_the_server_moves_on_before_the_device_is_gone() {
    only_on_a_private_server();
    let song = Song::new("left");
    let (player, events) = player_on_usb();
    player.play(song.media("a"), None).unwrap();
    assert!(matches!(next_event(&events), EventKind::Started { .. }));
    wait_until(&player, "plays on USB", |s| {
        s.output.as_deref() == Some("USB") && s.position.get() > 300_000_000
    });
    let speakers = Listener::on("speakers");
    std::thread::sleep(Duration::from_millis(300));
    if chosen() {
        // The default does not matter, but the server can still move the stream.
        move_stream_to_speakers();
    } else {
        shell("pactl set-default-sink speakers");
    }
    assert!(matches!(next_event(&events), EventKind::OutputLost { .. }));
    std::thread::sleep(Duration::from_millis(300));
    let leaked = speakers.loud();
    println!("{leaked} samples on the speakers before the pause");
    std::thread::sleep(Duration::from_millis(1200));
    unplug();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(speakers.loud(), leaked, "played on after the loss");
    assert_eq!(player.snapshot().state, PlaybackState::Paused);
    plug_in();
    if !chosen() {
        shell("pactl set-default-sink usb");
    }
    assert_eq!(next_event(&events), EventKind::OutputReturned);
}

/// The window sleeps while nothing plays, so it has to be told.
#[test]
#[ignore = "needs scripts/test-output-loss.sh"]
fn the_name_of_the_output_is_announced_while_paused() {
    only_on_a_private_server();
    let song = Song::new("name");
    // Before anything was played.
    let (player, events) = player_on_usb();
    if !chosen() {
        wait_for_name(&events, Some("USB"));
    }
    player.play(song.media("a"), None).unwrap();
    wait_until(&player, "plays on USB", |s| s.position.get() > 300_000_000);
    player.pause().unwrap();
    wait_until(&player, "pauses", |s| s.state == PlaybackState::Paused);

    unplug();
    wait_for_name(&events, Some("Speakers"));
    assert_eq!(player.snapshot().output.as_deref(), Some("Speakers"));
    shell("pactl unload-module $(pactl list short modules | grep sink_name=speakers | cut -f1)");
    wait_for_name(&events, None);
    // The server puts a sink that discards everything in its place.
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(player.snapshot().output, None);
    plug_in();
    wait_for_name(&events, Some("USB"));
    // The user paused, so a device that comes back starts nothing.
    assert_eq!(player.snapshot().state, PlaybackState::Paused);
}

/// Without the plugin only the PulseAudio source is left. It names the default of
/// before, so nobody can tell when the device is back.
#[test]
#[ignore = "needs scripts/test-output-loss.sh"]
fn without_the_pipewire_plugin_it_pauses_and_knows_that_it_cannot_resume() {
    only_on_a_private_server();
    let song = Song::new("plugin");
    assert!(
        player_on_usb().0.notices_returns(),
        "the plugin has to be installed"
    );
    let registry = gst::Registry::get();
    registry.remove_plugin(&registry.find_plugin("pipewire").unwrap());

    let (player, events) = player_on_usb();
    // A chosen device only has to be there, so the outdated default does no harm.
    assert_eq!(player.notices_returns(), chosen());
    player.play(song.media("a"), None).unwrap();
    assert!(matches!(next_event(&events), EventKind::Started { .. }));
    wait_until(&player, "plays", |s| s.position.get() > 300_000_000);
    unplug();
    assert!(matches!(next_event(&events), EventKind::OutputLost { .. }));
    let held = player.snapshot();
    assert_eq!(held.state, PlaybackState::Paused);
    player.resume().unwrap();
    wait_until(&player, "plays on request", |s| s.position > held.position);
}

#[test]
#[ignore = "needs scripts/test-output-loss.sh"]
fn a_chosen_output_is_used_at_once_and_the_system_keeps_its_own() {
    only_on_a_private_server();
    let song = Song::new("choose");
    let (sender, events) = channel();
    let player = Player::new(Output::System, sender).unwrap();
    player.play(song.media("a"), None).unwrap();
    assert!(matches!(next_event(&events), EventKind::Started { .. }));
    let plays_on = |name: &str, from| {
        wait_until(&player, name, |s| {
            s.output.as_deref() == Some(name) && s.position.get() > from + 300_000_000
        });
    };
    plays_on("USB", 0);

    let before = player.snapshot().position;
    choose(&player, "speakers");
    plays_on("Speakers", before.get());
    let (usb, speakers) = (Listener::on("usb"), Listener::on("speakers"));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(usb.loud(), 0, "still on USB");
    assert!(speakers.loud() > 0, "not on the speakers");
    shell("test \"$(pactl get-default-sink)\" = usb");

    // Taking the default away does not concern the chosen output.
    unplug();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(player.snapshot().state, PlaybackState::Playing);
    plug_in();
    std::thread::sleep(Duration::from_millis(500));

    // While paused, the change makes no sound.
    player.pause().unwrap();
    wait_until(&player, "pauses", |s| s.state == PlaybackState::Paused);
    let held = player.snapshot().position;
    player.choose_output(None).unwrap();
    wait_until(&player, "follows the system", |s| {
        s.output.as_deref() == Some("USB")
    });
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(player.snapshot().state, PlaybackState::Paused);
    assert_eq!(player.snapshot().position, held);
    let usb = Listener::on("usb");
    player.resume().unwrap();
    plays_on("USB", held.get());
    assert!(usb.loud() > 0, "not on USB");
    assert!(
        events
            .try_iter()
            .all(|event| matches!(event.kind, EventKind::OutputChanged { .. })),
        "the same track was announced twice"
    );
}

/// After playing on elsewhere, the chosen device takes the music back, as the
/// default of the system does.
#[test]
#[ignore = "needs scripts/test-output-loss.sh"]
fn a_chosen_output_that_comes_back_later_takes_the_music_again() {
    only_on_a_private_server();
    let song = Song::new("later");
    let (player, events) = player_on_usb();
    wait_on_speakers(&player, &events, &song);
    // A new track is a new stream, opened while the device is gone.
    player.play(song.media("b"), None).unwrap();
    assert!(matches!(next_event(&events), EventKind::Started { .. }));
    wait_until(&player, "plays on speakers", |s| {
        s.output.as_deref() == Some("Speakers") && s.position.get() > 300_000_000
    });
    plug_in();
    wait_for_name(&events, Some("USB"));
    std::thread::sleep(Duration::from_millis(1500));
    let (usb, speakers) = (Listener::on("usb"), Listener::on("speakers"));
    std::thread::sleep(Duration::from_millis(500));
    assert!(usb.loud() > 0, "not on USB");
    assert_eq!(speakers.loud(), 0, "still on the speakers");
    assert_eq!(player.snapshot().state, PlaybackState::Playing);
}

/// Bluetooth headphones that are switched off can stay listed after the server took
/// the music away. Pressing play must not go back to them.
#[test]
#[ignore = "needs scripts/test-output-loss.sh"]
fn playing_on_does_not_go_back_to_a_device_that_is_still_listed() {
    only_on_a_private_server();
    let song = Song::new("listed");
    let (player, events) = player_on_usb();
    player.play(song.media("a"), None).unwrap();
    assert!(matches!(next_event(&events), EventKind::Started { .. }));
    wait_until(&player, "plays on USB", |s| {
        s.output.as_deref() == Some("USB") && s.position.get() > 300_000_000
    });
    if chosen() {
        move_stream_to_speakers();
    } else {
        shell("pactl set-default-sink speakers");
    }
    assert!(matches!(next_event(&events), EventKind::OutputLost { .. }));
    std::thread::sleep(Duration::from_millis(500));
    let held = player.snapshot().position;
    player.resume().unwrap();
    wait_until(&player, "plays on speakers", |s| {
        s.output.as_deref() == Some("Speakers") && s.position.get() > held.get() + 300_000_000
    });
    // Only now the device goes for good, which is no second loss.
    std::thread::sleep(Duration::from_millis(2500));
    unplug();
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(player.snapshot().state, PlaybackState::Playing);
    assert_eq!(player.snapshot().output.as_deref(), Some("Speakers"));
}

/// The second time the sources of devices can be outdated.
#[test]
#[ignore = "needs scripts/test-output-loss.sh"]
fn playing_on_works_again_after_the_device_was_back() {
    only_on_a_private_server();
    let song = Song::new("again");
    let (player, events) = player_on_usb();
    for round in 0..3 {
        println!("round {round}");
        wait_on_speakers(&player, &events, &song);
        let held = player.snapshot().position;
        player.resume().unwrap();
        wait_until(&player, "plays on speakers", |s| {
            s.output.as_deref() == Some("Speakers") && s.position.get() > held.get() + 300_000_000
        });
        plug_in();
        if !chosen() {
            shell("pactl set-default-sink usb");
        }
        wait_for_name(&events, Some("USB"));
        std::thread::sleep(Duration::from_millis(1500));
    }
}
