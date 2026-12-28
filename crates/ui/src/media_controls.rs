// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
//! Media keys, the lock screen, and the player controls of the desktop.
//!
//! They all speak MPRIS: the player offers an object on D-Bus with what plays and
//! with methods such as `PlayPause`. D-Bus runs on threads of its own. The window
//! hands over a [`Status`], and gets every [`Command`] back.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use player_core::Nanoseconds;
use zbus::fdo::{Properties, RequestNameFlags};
use zbus::object_server::SignalEmitter;
use zbus::{block_on, connection, Connection, Error, ObjectPath, OwnedVariant, Variant};

const PATH: &str = "/org/mpris/MediaPlayer2";
const NAME: &str = "org.mpris.MediaPlayer2.rellura";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
/// The path that MPRIS reserves for "nothing is loaded".
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";
/// The clocks of both sides drift a little. A larger step is a jump.
const JUMP: Duration = Duration::from_secs(1);

/// What the desktop asks for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Command {
    PlayPause,
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    SeekBy(Nanoseconds),
    /// Only while this track is still the current one.
    SeekTo {
        track: u64,
        position: Nanoseconds,
    },
    Volume(f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Playback {
    Playing,
    Paused,
    #[default]
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct NowPlaying {
    /// Differs for every track shown, also when the same file plays again.
    pub number: u64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub length: Nanoseconds,
}

/// Everything the desktop is told about, without the position.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Status {
    pub playback: Playback,
    pub track: Option<NowPlaying>,
    pub volume: f64,
    pub can_play: bool,
    pub can_go_next: bool,
    pub can_seek: bool,
}

impl Status {
    fn playback_text(&self) -> &'static str {
        match self.playback {
            Playback::Playing => "Playing",
            Playback::Paused => "Paused",
            Playback::Stopped => "Stopped",
        }
    }

    fn metadata(&self) -> HashMap<&'static str, Variant<'static>> {
        let Some(track) = &self.track else {
            return HashMap::from([(
                "mpris:trackid",
                ObjectPath::from_static_str_unchecked(NO_TRACK).into(),
            )]);
        };
        let mut data = HashMap::from([
            (
                "mpris:trackid",
                ObjectPath::from_string_unchecked(track_path(track.number)).into(),
            ),
            ("xesam:title", track.title.clone().into()),
        ]);
        // A missing entry means unknown. An empty one would be shown.
        if !track.artist.is_empty() {
            data.insert("xesam:artist", vec![track.artist.clone()].into());
        }
        if !track.album.is_empty() {
            data.insert("xesam:album", track.album.clone().into());
        }
        if track.length.get() > 0 {
            data.insert("mpris:length", microseconds(track.length).into());
        }
        data
    }

    /// The properties of the player that differ from `before`.
    fn changes(&self, before: &Self) -> HashMap<&'static str, Variant<'static>> {
        let mut changed = HashMap::new();
        if self.playback != before.playback {
            changed.insert("PlaybackStatus", self.playback_text().into());
        }
        if self.track != before.track {
            changed.insert("Metadata", self.metadata().into());
        }
        if self.volume != before.volume {
            changed.insert("Volume", self.volume.into());
        }
        if self.can_play != before.can_play {
            changed.insert("CanPlay", self.can_play.into());
        }
        if self.can_go_next != before.can_go_next {
            changed.insert("CanGoNext", self.can_go_next.into());
        }
        if self.can_seek != before.can_seek {
            changed.insert("CanSeek", self.can_seek.into());
        }
        // Both depend on whether a track is loaded.
        if self.track.is_some() != before.track.is_some() {
            changed.insert("CanPause", self.track.is_some().into());
            changed.insert("CanGoPrevious", self.track.is_some().into());
        }
        changed
    }
}

fn track_path(number: u64) -> String {
    format!("/io/github/rellura/Rellura/track/{number}")
}

/// MPRIS counts in microseconds.
fn microseconds(time: Nanoseconds) -> i64 {
    time.get() / 1_000
}

fn from_microseconds(time: i64) -> Nanoseconds {
    Nanoseconds::from_nanos(time.saturating_mul(1_000))
}

/// Shared with the threads of D-Bus, which answer questions from it.
#[derive(Debug)]
struct Shown {
    status: Status,
    position: Nanoseconds,
    /// When `position` was right.
    since: Instant,
}

impl Shown {
    fn position_at(&self, now: Instant) -> Nanoseconds {
        if self.status.playback != Playback::Playing {
            return self.position;
        }
        let passed = now.duration_since(self.since).as_nanos();
        self.position.saturating_add(Nanoseconds::from_nanos(
            i64::try_from(passed).unwrap_or(i64::MAX),
        ))
    }

    /// Takes the new state and returns what has to be announced.
    fn replace(&mut self, status: Status, position: Nanoseconds, now: Instant) -> News {
        let number = |status: &Status| status.track.as_ref().map(|track| track.number);
        let expected = self.position_at(now).get();
        let jumped = number(&status) == number(&self.status)
            && u128::from(position.get().abs_diff(expected)) > JUMP.as_nanos();
        let changed = status.changes(&self.status);
        *self = Self {
            status,
            position,
            since: now,
        };
        News {
            changed,
            jumped_to: jumped.then_some(position),
        }
    }
}

struct News {
    changed: HashMap<&'static str, Variant<'static>>,
    jumped_to: Option<Nanoseconds>,
}

type Deliver = Arc<dyn Fn(Command) + Send + Sync>;

fn lock(shown: &Mutex<Shown>) -> MutexGuard<'_, Shown> {
    shown.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Root;

/// Names the player. The desktop entry brings the icon.
#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    // A program may not raise its own window on Wayland, so this is not offered.
    fn raise(&self) {}

    fn quit(&self) {}

    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn identity(&self) -> &str {
        "Rellura"
    }

    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        crate::gui::APP_ID
    }

    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

struct Controls {
    shown: Arc<Mutex<Shown>>,
    deliver: Deliver,
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Controls {
    fn next(&self) {
        (self.deliver)(Command::Next);
    }

    fn previous(&self) {
        (self.deliver)(Command::Previous);
    }

    fn pause(&self) {
        (self.deliver)(Command::Pause);
    }

    fn play_pause(&self) {
        (self.deliver)(Command::PlayPause);
    }

    fn stop(&self) {
        (self.deliver)(Command::Stop);
    }

    fn play(&self) {
        (self.deliver)(Command::Play);
    }

    fn seek(&self, offset: i64) {
        (self.deliver)(Command::SeekBy(from_microseconds(offset)));
    }

    fn set_position(&self, track: ObjectPath<'_>, position: i64) {
        let current = lock(&self.shown)
            .status
            .track
            .as_ref()
            .map(|track| (track.number, microseconds(track.length)));
        // MPRIS wants a late request and one outside the track to be ignored.
        if let Some((number, length)) = current {
            if track.as_str() == track_path(number) && (0..=length).contains(&position) {
                (self.deliver)(Command::SeekTo {
                    track: number,
                    position: from_microseconds(position),
                });
            }
        }
    }

    fn open_uri(&self, _uri: &str) -> zbus::fdo::Result<()> {
        Err(zbus::fdo::Error::NotSupported(
            "Rellura plays only its collection".to_owned(),
        ))
    }

    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    fn playback_status(&self) -> &str {
        lock(&self.shown).status.playback_text()
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedVariant> {
        lock(&self.shown)
            .status
            .metadata()
            .into_iter()
            // Fails only for file descriptors.
            .filter_map(|(key, value)| Some((key.to_owned(), value.try_into().ok()?)))
            .collect()
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        lock(&self.shown).status.volume
    }

    #[zbus(property)]
    fn set_volume(&self, volume: f64) {
        // Anyone can send a number that is none.
        if volume.is_finite() {
            (self.deliver)(Command::Volume(volume.clamp(0.0, 1.0)));
        }
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        microseconds(lock(&self.shown).position_at(Instant::now()))
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        lock(&self.shown).status.can_go_next
    }

    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        lock(&self.shown).status.track.is_some()
    }

    #[zbus(property)]
    fn can_play(&self) -> bool {
        lock(&self.shown).status.can_play
    }

    #[zbus(property)]
    fn can_pause(&self) -> bool {
        lock(&self.shown).status.track.is_some()
    }

    #[zbus(property)]
    fn can_seek(&self) -> bool {
        lock(&self.shown).status.can_seek
    }

    #[zbus(property(emits_changed_signal = "const"))]
    fn can_control(&self) -> bool {
        true
    }
}

/// The side of the window.
pub(crate) struct MediaControls {
    shown: Arc<Mutex<Shown>>,
    news: Sender<News>,
}

impl MediaControls {
    /// Offers the player to the desktop. `deliver` runs on a thread of D-Bus.
    /// Without a session bus the player works as before, only without media keys.
    pub fn start(deliver: impl Fn(Command) + Send + Sync + 'static) -> Self {
        let (controls, player, inbox) = Self::new(deliver);
        // Ends when the window drops its side.
        std::thread::spawn(move || {
            let result = connect(player).and_then(|bus| announce(&bus, &inbox));
            if let Err(error) = result {
                eprintln!("no media keys: {error}");
            }
        });
        controls
    }

    fn new(deliver: impl Fn(Command) + Send + Sync + 'static) -> (Self, Controls, Receiver<News>) {
        let shown = Arc::new(Mutex::new(Shown {
            status: Status::default(),
            position: Nanoseconds::default(),
            since: Instant::now(),
        }));
        let (news, inbox) = channel();
        let player = Controls {
            shown: shown.clone(),
            deliver: Arc::new(deliver),
        };
        (Self { shown, news }, player, inbox)
    }

    /// Cheap when nothing changed, so it can be called for every picture.
    pub fn show(&self, status: Status, position: Nanoseconds) {
        let news = lock(&self.shown).replace(status, position, Instant::now());
        if !news.changed.is_empty() || news.jumped_to.is_some() {
            // Fails only without a bus, and then nobody listens.
            let _ = self.news.send(news);
        }
    }
}

fn connect(player: Controls) -> zbus::Result<Connection> {
    block_on(async {
        let bus = connection::Builder::session()
            .serve_at(PATH, Root)
            .serve_at(PATH, player)
            .build()
            .await?;
        // The name last: whoever sees it finds the object ready. By default zbus lets
        // a second window take it from the first, and the keys with it.
        let keep = RequestNameFlags::DO_NOT_QUEUE;
        match bus.request_name_with_flags(NAME, keep).await {
            // MPRIS has this ending for a second window.
            Err(Error::NameTaken) => {
                let name = format!("{NAME}.instance{}", std::process::id());
                bus.request_name_with_flags(name, keep).await?;
            }
            other => {
                other?;
            }
        }
        Ok(bus)
    })
}

/// Sends every change until the window is gone.
fn announce(bus: &Connection, inbox: &Receiver<News>) -> zbus::Result<()> {
    let emitter = SignalEmitter::new(bus, PATH)?;
    while let Ok(news) = inbox.recv() {
        block_on(async {
            if !news.changed.is_empty() {
                let player = PLAYER.try_into()?;
                Properties::properties_changed(&emitter, player, news.changed, (&[][..]).into())
                    .await?;
            }
            if let Some(position) = news.jumped_to {
                Controls::seeked(&emitter, microseconds(position)).await?;
            }
            Ok::<_, Error>(())
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::poll_fn;
    use std::os::unix::net::UnixStream;
    use std::pin::Pin;
    use zbus::connection::Builder;
    use zbus::export::futures_core::Stream;
    use zbus::{Guid, Proxy};

    fn track(number: u64, title: &str) -> Option<NowPlaying> {
        Some(NowPlaying {
            number,
            title: title.to_owned(),
            artist: "Ada".to_owned(),
            length: Nanoseconds::from_secs(100),
            ..NowPlaying::default()
        })
    }

    fn playing(number: u64, title: &str) -> Status {
        Status {
            playback: Playback::Playing,
            track: track(number, title),
            volume: 0.5,
            can_play: true,
            can_go_next: true,
            can_seek: true,
        }
    }

    /// A desktop and a player on a pair of sockets, so no bus is needed.
    struct Desktop {
        controls: MediaControls,
        commands: Receiver<Command>,
        proxy: Proxy<'static>,
        _player: Connection,
    }

    impl Desktop {
        fn call(&self, method: &str) {
            block_on(self.proxy.call_method(method, &())).unwrap();
        }

        fn get<T>(&self, property: &str) -> T
        where
            T: zbus::Type + zbus::export::serde::de::DeserializeOwned,
        {
            block_on(self.proxy.get_property(property)).unwrap()
        }
    }

    fn desktop() -> Desktop {
        let (sender, commands) = channel();
        let (controls, player, inbox) = MediaControls::new(move |command| {
            let _ = sender.send(command);
        });
        let (ours, theirs) = UnixStream::pair().unwrap();
        // Both ends greet each other, so one of them needs its own thread.
        let served = std::thread::spawn(move || {
            block_on(
                Builder::unix_stream(theirs)
                    .server(Guid::generate())
                    .p2p()
                    .serve_at(PATH, Root)
                    .serve_at(PATH, player)
                    .build(),
            )
            .unwrap()
        });
        let ours = block_on(Builder::unix_stream(ours).p2p().build()).unwrap();
        let player = served.join().unwrap();
        let bus = player.clone();
        std::thread::spawn(move || announce(&bus, &inbox));
        let proxy = block_on(
            zbus::proxy::Builder::new(&ours)
                .destination("org.example.Player")
                .path(PATH)
                .interface(PLAYER)
                .cache_properties(zbus::proxy::CacheProperties::No)
                .build(),
        )
        .unwrap();
        Desktop {
            controls,
            commands,
            proxy,
            _player: player,
        }
    }

    #[test]
    fn the_keys_of_the_desktop_reach_the_window() {
        let desktop = desktop();
        for (method, command) in [
            ("PlayPause", Command::PlayPause),
            ("Play", Command::Play),
            ("Pause", Command::Pause),
            ("Stop", Command::Stop),
            ("Next", Command::Next),
            ("Previous", Command::Previous),
        ] {
            desktop.call(method);
            assert_eq!(desktop.commands.recv().unwrap(), command, "{method}");
        }
        block_on(desktop.proxy.call_method("Seek", &(-2_000_000i64))).unwrap();
        let back = Command::SeekBy(Nanoseconds::from_secs(-2));
        assert_eq!(desktop.commands.recv().unwrap(), back);
    }

    #[test]
    fn the_desktop_reads_what_plays() {
        let desktop = desktop();
        assert_eq!(desktop.get::<String>("PlaybackStatus"), "Stopped");
        assert!(!desktop.get::<bool>("CanPause"));

        let position = Nanoseconds::from_secs(7);
        desktop.controls.show(playing(1, "One"), position);
        assert_eq!(desktop.get::<String>("PlaybackStatus"), "Playing");
        assert!(desktop.get::<bool>("CanPause"));
        let data: HashMap<String, OwnedVariant> = desktop.get("Metadata");
        let text = |key: &str| String::try_from(data[key].clone()).unwrap();
        assert_eq!(text("xesam:title"), "One");
        assert_eq!(data["mpris:length"], OwnedVariant::from(100_000_000i64));
        assert!(!data.contains_key("xesam:album"), "unknown, not empty");
        let position: i64 = desktop.get("Position");
        assert!((7_000_000..12_000_000).contains(&position), "{position}");
    }

    #[test]
    fn a_new_track_is_announced_and_an_unchanged_one_is_not() {
        let desktop = desktop();
        let mut signals = block_on(desktop.proxy.receive_all_signals()).unwrap();
        let start = Nanoseconds::default();
        desktop.controls.show(playing(1, "One"), start);
        desktop.controls.show(playing(1, "One"), start);
        desktop.controls.show(playing(2, "Two"), start);
        // The proxy hears only signals of the player, so a jump marks the end.
        desktop
            .controls
            .show(playing(2, "Two"), Nanoseconds::from_secs(50));
        let next = poll_fn(|context| Pin::new(&mut signals).poll_next(context));
        let signal = block_on(next).unwrap();
        assert_eq!(signal.header().member().unwrap().as_str(), "Seeked");
        let position: i64 = signal.body().deserialize().unwrap();
        assert_eq!(position, 50_000_000);
    }

    #[test]
    fn only_what_changed_is_announced() {
        let (now, start) = (Instant::now(), Nanoseconds::default());
        let mut shown = Shown {
            status: Status::default(),
            position: start,
            since: now,
        };
        let first = shown.replace(playing(1, "One"), start, now);
        assert!(first.changed.contains_key("Metadata"));
        assert!(first.changed.contains_key("CanPause"));

        // Two seconds later, exactly where it should be.
        let later = now + Duration::from_secs(2);
        let same = shown.replace(playing(1, "One"), Nanoseconds::from_secs(2), later);
        assert!(same.changed.is_empty() && same.jumped_to.is_none());

        let next = shown.replace(playing(2, "Two"), start, later);
        assert_eq!(next.changed.keys().collect::<Vec<_>>(), [&"Metadata"]);
        assert!(next.jumped_to.is_none(), "a new track starts at its start");
    }

    #[test]
    fn a_seek_for_an_earlier_track_or_outside_this_one_is_ignored() {
        let desktop = desktop();
        desktop
            .controls
            .show(playing(2, "Two"), Nanoseconds::default());
        let seek = |number: u64, position: i64| {
            let path = ObjectPath::try_from(track_path(number)).unwrap();
            block_on(desktop.proxy.call_method("SetPosition", &(path, position))).unwrap();
        };
        seek(1, 5_000_000);
        seek(2, 500_000_000);
        seek(2, 5_000_000);
        let wanted = Command::SeekTo {
            track: 2,
            position: Nanoseconds::from_secs(5),
        };
        assert_eq!(desktop.commands.try_iter().collect::<Vec<_>>(), [wanted]);
    }

    #[test]
    fn a_volume_that_is_no_number_is_ignored() {
        let desktop = desktop();
        for volume in [f64::NAN, 7.0] {
            block_on(desktop.proxy.set_property("Volume", volume)).unwrap();
        }
        let commands: Vec<_> = desktop.commands.try_iter().collect();
        assert_eq!(commands, [Command::Volume(1.0)]);
    }
}
