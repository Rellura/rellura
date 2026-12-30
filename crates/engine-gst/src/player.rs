// SPDX-License-Identifier: GPL-3.0-or-later
//! In-process playback on `playbin3`.
//!
//! One thread owns the pipeline. Requests arrive through a bounded channel and
//! each one posts a wake message on the bus, so the thread sleeps on one place.
//! Events are never dropped. Position is a snapshot that is overwritten.
//!
//! GStreamer callbacks run on streaming threads. They only touch [`Slots`].

use std::collections::VecDeque;
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gstreamer as gst;
use gstreamer::prelude::*;
use player_core::{Nanoseconds, PlaybackState, TrackId, Transport};

use crate::outputs::{
    default_is_current, read_devices, stream_device, Chosen, OutputChange, OutputDevice,
    OutputWatch,
};

const REQUEST_LIMIT: usize = 64;
/// Position is read at most thirty times a second, and only while playing.
const POSITION_INTERVAL: gst::ClockTime = gst::ClockTime::from_mseconds(34);
/// A failed preload can swallow the end of the current track. Without progress
/// for this long, the track is treated as finished.
const DRAIN_LIMIT: Duration = Duration::from_millis(700);
/// How long a handover may keep a stop waiting. It normally takes milliseconds.
const SWITCH_LIMIT: Duration = Duration::from_millis(500);

/// A change can be announced a moment before the list shows it. The list is read
/// at once and again after this.
const OUTPUTS_SETTLE: Duration = Duration::from_millis(200);

/// How long the server may take to move the paused stream to a returned device.
/// After that the stream is opened again, once, with the same limit.
const MOVE_LIMIT: Duration = Duration::from_secs(2);

/// How often the stream is asked where it is meanwhile.
const MOVE_INTERVAL: gst::ClockTime = gst::ClockTime::from_mseconds(20);

/// Something the pipeline can open. The URI may expire, so it is never identity.
#[derive(Clone, PartialEq, Eq)]
pub struct Media {
    pub id: TrackId,
    uri: String,
}

impl fmt::Debug for Media {
    /// A URI can carry credentials, so it stays out of logs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Media").field("id", &self.id).finish()
    }
}

impl Media {
    pub fn from_path(id: TrackId, path: &Path) -> Result<Self, PlayerError> {
        let absolute = std::path::absolute(path).map_err(|e| PlayerError(e.to_string()))?;
        let uri = gst::glib::filename_to_uri(absolute, None)
            .map_err(|e| PlayerError(e.to_string()))?
            .to_string();
        Ok(Self { id, uri })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerError(String);

impl fmt::Display for PlayerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PlayerError {}

/// Every event carries the generation of the [`Player::play`] call it belongs to.
/// A receiver drops events from an older generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub generation: u64,
    pub kind: EventKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventKind {
    /// This track reached the sink. `gapless` is true for a preloaded handoff.
    Started { id: TrackId, gapless: bool },
    /// Nothing is left to play.
    Finished,
    /// The current track failed and playback stopped.
    Failed { id: TrackId, problem: Problem },
    /// The preloaded track failed. The current track keeps playing.
    NextFailed { id: TrackId, problem: Problem },
    /// The output went away while a track played. Playback is paused, so the
    /// music does not move to another output by itself.
    OutputLost { output: String },
    /// The same output is back and playback went on.
    OutputReturned,
    /// The device is back, but the system plays this stream on `output`.
    /// Playback stays paused until the user wants it there.
    OutputElsewhere { output: String },
    /// The music goes to another output now, or none is left, or the list in
    /// [`Player::outputs`] changed. Also sent while nothing plays, so the names on
    /// screen stay right.
    OutputChanged { output: Option<String> },
}

/// Why a track cannot be played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// No plugin of GStreamer can decode it. Its own name for what is missing,
    /// such as `audio/x-midi-event decoder`.
    MissingDecoder(String),
    /// In the words of GStreamer.
    Other(String),
}

/// `GST_DEBUG=player-outputs:5` prints every look at the devices.
static CAT: LazyLock<gst::DebugCategory> = LazyLock::new(|| {
    gst::DebugCategory::new(
        "player-outputs",
        gst::DebugColorFlags::empty(),
        Some("Where the music is heard"),
    )
});

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSnapshot {
    pub generation: u64,
    pub state: PlaybackState,
    /// Asked to play, and no sample has reached the sink yet.
    pub loading: bool,
    pub position: Nanoseconds,
    pub length: Nanoseconds,
    /// GStreamer plugin that decodes the current track.
    pub decoder: Option<String>,
    /// Name of the output, when the sound server tells.
    pub output: Option<String>,
    /// From the play request to a prerolled sink.
    pub start_latency: Option<Duration>,
}

impl Default for PlayerSnapshot {
    fn default() -> Self {
        Self {
            generation: 0,
            state: PlaybackState::Empty,
            loading: false,
            position: Nanoseconds::default(),
            length: Nanoseconds::default(),
            decoder: None,
            output: None,
            start_latency: None,
        }
    }
}

enum Request {
    Play {
        generation: u64,
        media: Media,
        next: Option<Media>,
    },
    SetNext {
        generation: u64,
        next: Option<Media>,
    },
    Pause,
    Resume,
    Stop,
    Seek(Nanoseconds),
    Volume(f64),
    ChooseOutput(Option<String>),
    Quit,
}

/// An output to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioOutput {
    /// Stable while the device exists, and what [`Player::choose_output`] takes.
    pub key: String,
    /// As the system shows it. Two devices can have the same.
    pub name: String,
}

/// Where the samples go.
pub enum Output {
    /// The system default sink. Other programs stay audible.
    System,
    /// A `gst-launch` style description. Tests capture samples with it.
    Description(String),
}

/// Handle to the playback thread. Dropping it stops playback and joins the thread.
pub struct Player {
    requests: SyncSender<Request>,
    bus: gst::Bus,
    generation: AtomicU64,
    snapshot: Arc<Mutex<PlayerSnapshot>>,
    outputs: Arc<Mutex<Vec<AudioOutput>>>,
    output_chosen: AtomicBool,
    notices_returns: bool,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    pub fn new(output: Output, events: Sender<Event>) -> Result<Self, PlayerError> {
        gst::init().map_err(|e| PlayerError(e.to_string()))?;
        let pipeline = gst::ElementFactory::make("playbin3")
            .build()
            .map_err(|e| PlayerError(e.to_string()))?
            .downcast::<gst::Pipeline>()
            .map_err(|_| PlayerError("playbin3 is not a pipeline".to_owned()))?;
        // Without this, embedded cover art opens a video window.
        pipeline.set_property_from_str("flags", "audio+soft-volume");
        let system_output = matches!(output, Output::System);
        if let Output::Description(text) = output {
            let sink = gst::parse::bin_from_description(&text, true)
                .map_err(|e| PlayerError(e.to_string()))?;
            pipeline.set_property("audio-sink", &sink);
        }
        let bus = pipeline
            .bus()
            .ok_or_else(|| PlayerError("the pipeline has no bus".to_owned()))?;
        let slots = Arc::new(Mutex::new(Slots::default()));
        connect_about_to_finish(&pipeline, &slots);
        watch_switching(&pipeline, &slots);

        let outputs_changed = Arc::new(AtomicBool::new(system_output));
        if system_output {
            // The sink tells when the server moves the stream.
            let (bus, changed) = (bus.clone(), outputs_changed.clone());
            pipeline.connect_deep_notify(Some("current-device"), move |_, _, _| {
                changed.store(true, Ordering::Release);
                wake(&bus);
            });
        }
        let monitor = system_output
            .then(|| watch_devices(&bus, &outputs_changed))
            .transpose()?;

        let (requests, inbox) = sync_channel(REQUEST_LIMIT);
        let snapshot = Arc::new(Mutex::new(PlayerSnapshot::default()));
        let present = Arc::new(Mutex::new(Vec::new()));
        let worker = Worker {
            pipeline,
            bus: bus.clone(),
            inbox,
            events,
            slots,
            snapshot: snapshot.clone(),
            transport: Transport::new(),
            generation: 0,
            current: None,
            started: false,
            announce: true,
            replacement: None,
            volume: 1.0,
            requested_at: None,
            draining: None,
            missing_decoder: None,
            wanted: None,
            group: None,
            parked: None,
            returning: None,
            monitor,
            outputs_changed,
            outputs_settle_at: None,
            outputs: OutputWatch::default(),
            present: present.clone(),
            chosen: Chosen::default(),
            sink: None,
        };
        let thread = std::thread::Builder::new()
            .name("playback".to_owned())
            .spawn(move || worker.run())
            .map_err(|e| PlayerError(e.to_string()))?;
        Ok(Self {
            requests,
            bus,
            generation: AtomicU64::new(0),
            snapshot,
            outputs: present,
            output_chosen: AtomicBool::new(false),
            notices_returns: default_is_current(),
            thread: Some(thread),
        })
    }

    /// Replaces whatever plays. `next` is handed over without a gap.
    pub fn play(&self, media: Media, next: Option<Media>) -> Result<u64, PlayerError> {
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        self.send(Request::Play {
            generation,
            media,
            next,
        })?;
        Ok(generation)
    }

    /// Changes the follower of the current track. Ignored for an old generation.
    pub fn set_next(&self, generation: u64, next: Option<Media>) -> Result<(), PlayerError> {
        self.send(Request::SetNext { generation, next })
    }

    pub fn pause(&self) -> Result<(), PlayerError> {
        self.send(Request::Pause)
    }

    pub fn resume(&self) -> Result<(), PlayerError> {
        self.send(Request::Resume)
    }

    pub fn stop(&self) -> Result<(), PlayerError> {
        self.send(Request::Stop)
    }

    pub fn seek(&self, to: Nanoseconds) -> Result<(), PlayerError> {
        self.send(Request::Seek(to))
    }

    /// `0.0` to `1.0` on a perceptual (cubic) scale.
    pub fn set_volume(&self, volume: f64) -> Result<(), PlayerError> {
        self.send(Request::Volume(volume.clamp(0.0, 1.0)))
    }

    pub fn snapshot(&self) -> PlayerSnapshot {
        lock(&self.snapshot).clone()
    }

    /// The outputs that are there now, by name. Empty until the first look, and
    /// without a sound server. A change is announced as [`EventKind::OutputChanged`].
    pub fn outputs(&self) -> Vec<AudioOutput> {
        lock(&self.outputs).clone()
    }

    /// Plays on this output from now on, or on the default of the system again.
    /// Other programs stay where they are. Music that plays goes on from its place
    /// after a short gap. While the output is gone, the system's default counts.
    pub fn choose_output(&self, key: Option<String>) -> Result<(), PlayerError> {
        let chosen = key.is_some();
        self.send(Request::ChooseOutput(key))?;
        self.output_chosen.store(chosen, Ordering::Relaxed);
        Ok(())
    }

    /// Whether playback goes on by itself when a lost output is back. A chosen one
    /// only has to be there again, which every source of devices tells.
    pub fn notices_returns(&self) -> bool {
        self.notices_returns || self.output_chosen.load(Ordering::Relaxed)
    }

    fn send(&self, request: Request) -> Result<(), PlayerError> {
        self.requests.try_send(request).map_err(|e| {
            PlayerError(
                match e {
                    TrySendError::Full(_) => "playback does not respond",
                    TrySendError::Disconnected(_) => "playback has ended",
                }
                .to_owned(),
            )
        })?;
        wake(&self.bus);
        Ok(())
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // Blocking send: a full queue is drained by the worker, a dead worker errors.
        let _ = self.requests.send(Request::Quit);
        wake(&self.bus);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The monitor reports on its own threads. They only raise a flag and wake the
/// playback thread, which then reads the list itself.
fn watch_devices(
    bus: &gst::Bus,
    changed: &Arc<AtomicBool>,
) -> Result<gst::DeviceMonitor, PlayerError> {
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Audio/Sink"), None);
    let (bus, changed) = (bus.clone(), changed.clone());
    monitor.bus().set_sync_handler(move |_, _| {
        changed.store(true, Ordering::Release);
        wake(&bus);
        gst::BusSyncReply::Drop
    });
    monitor.start().map_err(|e| PlayerError(e.to_string()))?;
    Ok(monitor)
}

fn wake(bus: &gst::Bus) {
    // A flushing bus rejects the message. The worker drains requests after it flushes.
    let _ = bus.post(gst::message::Application::new(gst::Structure::new_empty(
        "wake",
    )));
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Shared with the `about-to-finish` callback.
#[derive(Default)]
struct Slots {
    /// Will be handed to the pipeline when the current track runs out of data.
    next: Option<Media>,
    /// Handed to the pipeline, `STREAM_START` not seen yet. Oldest first, because
    /// a very short file can run out before its own start reaches the bus.
    expected: VecDeque<Media>,
    /// Handovers in which the pipeline still holds the source of the old track.
    switching: usize,
}

/// Notices when the pipeline has let go of the old track's source.
fn watch_switching(pipeline: &gst::Pipeline, slots: &Arc<Mutex<Slots>>) {
    let slots = Arc::downgrade(slots);
    pipeline.connect("deep-element-removed", false, move |values| {
        let element = values.get(2)?.get::<gst::Element>().ok()?;
        if element.factory()?.name() == "urisourcebin" {
            let slots = slots.upgrade()?;
            let mut slots = lock(&slots);
            slots.switching = slots.switching.saturating_sub(1);
        }
        None
    });
}

fn connect_about_to_finish(pipeline: &gst::Pipeline, slots: &Arc<Mutex<Slots>>) {
    let slots = Arc::downgrade(slots);
    pipeline.connect("about-to-finish", false, move |values| {
        let slots = slots.upgrade()?;
        let playbin = values.first()?.get::<gst::Element>().ok()?;
        let uri = {
            let mut slots = lock(&slots);
            let next = slots.next.take()?;
            let uri = next.uri.clone();
            slots.expected.push_back(next);
            slots.switching += 1;
            uri
        };
        // Not under the lock: setting the URI can start the next source at once.
        playbin.set_property("uri", uri);
        None
    });
}

struct Drain {
    position: Nanoseconds,
    since: Instant,
}

/// What to restore after the output itself failed and the pipeline was closed.
struct Parked {
    next: Option<Media>,
    position: Nanoseconds,
    announced: bool,
}

/// The lost device is the default again, and the stream is not confirmed on it.
struct Returning {
    device: String,
    since: Instant,
    reopened: bool,
}

struct Worker {
    pipeline: gst::Pipeline,
    bus: gst::Bus,
    inbox: Receiver<Request>,
    events: Sender<Event>,
    slots: Arc<Mutex<Slots>>,
    snapshot: Arc<Mutex<PlayerSnapshot>>,
    transport: Transport,
    generation: u64,
    current: Option<Media>,
    /// The current track reached the sink.
    started: bool,
    /// False while the same track is reopened, so a listener hears of it once.
    announce: bool,
    /// The follower changed after the old one was handed to the pipeline.
    replacement: Option<Option<Media>>,
    volume: f64,
    requested_at: Option<Instant>,
    /// Set after a failed preload, see [`DRAIN_LIMIT`].
    draining: Option<Drain>,
    /// What the last file lacked. The error that ends it comes a little later.
    missing_decoder: Option<String>,
    /// Where to seek as soon as the pipeline can.
    wanted: Option<Nanoseconds>,
    /// The group of streams that plays, as GStreamer numbers them.
    group: Option<gst::GroupId>,
    parked: Option<Parked>,
    returning: Option<Returning>,
    /// Only for the system output.
    monitor: Option<gst::DeviceMonitor>,
    outputs_changed: Arc<AtomicBool>,
    outputs_settle_at: Option<Instant>,
    outputs: OutputWatch,
    /// What [`Player::outputs`] returns.
    present: Arc<Mutex<Vec<AudioOutput>>>,
    chosen: Chosen,
    /// Leads to the chosen output. `None` lets GStreamer find the default.
    sink: Option<gst::Element>,
}

impl Worker {
    fn run(mut self) {
        loop {
            while let Ok(request) = self.inbox.try_recv() {
                if matches!(request, Request::Quit) {
                    self.halt(gst::State::Null);
                    if let Some(monitor) = &self.monitor {
                        monitor.stop();
                    }
                    return;
                }
                self.handle_request(request);
            }
            if self.outputs_changed.swap(false, Ordering::Acquire) {
                self.follow_outputs();
                self.outputs_settle_at = Some(Instant::now() + OUTPUTS_SETTLE);
            } else if self
                .outputs_settle_at
                .is_some_and(|at| Instant::now() >= at)
            {
                self.outputs_settle_at = None;
                self.follow_outputs();
            }
            self.check_returning();
            // Without a reason to look again, sleep until something happens.
            let poll = if self.returning.is_some() || self.wanted.is_some() {
                Some(MOVE_INTERVAL)
            } else if self.transport.state() == PlaybackState::Playing
                || self.outputs_settle_at.is_some()
            {
                Some(POSITION_INTERVAL)
            } else {
                None
            };
            let message = self.bus.timed_pop(poll);
            if let Some(message) = message {
                self.handle_message(&message);
            }
            self.seek_if_wanted();
            self.refresh_position();
        }
    }

    fn handle_request(&mut self, request: Request) {
        match request {
            Request::Play {
                generation,
                media,
                next,
            } => {
                self.generation = generation;
                self.start(media, next, None);
            }
            Request::SetNext { generation, next } => {
                if generation == self.generation {
                    self.set_next(next);
                }
            }
            Request::Pause => {
                if self.transport.state() == PlaybackState::Playing {
                    self.transport.pause();
                    self.set_state(gst::State::Paused);
                }
            }
            Request::Resume => match (self.transport.state(), self.current.clone()) {
                (PlaybackState::Paused, _) => {
                    let lost = !self.transport.sink_present();
                    self.accept_output();
                    if lost && self.sink.is_some() && self.parked.is_none() {
                        // The stream was opened for the lost device. Do not rely on
                        // the server to take it elsewhere.
                        self.parked = Some(self.park());
                    }
                    self.transport.play();
                    self.play_pipeline();
                }
                // Played to the end or failed: play the same track again.
                (PlaybackState::Idle | PlaybackState::Error, Some(media)) => {
                    self.start(media, None, None);
                }
                _ => {}
            },
            Request::Stop => {
                self.halt(gst::State::Ready);
                self.transport.stop();
                self.current = None;
                lock(&self.snapshot).position = Nanoseconds::default();
            }
            Request::Seek(to) => self.seek(to),
            Request::Volume(volume) => {
                self.volume = volume;
                self.apply_volume();
            }
            Request::ChooseOutput(key) => self.choose_output(key),
            Request::Quit => {}
        }
        self.publish_state();
    }

    fn start(&mut self, media: Media, next: Option<Media>, at: Option<Nanoseconds>) {
        self.accept_output();
        self.transport.load(media.id.clone());
        self.transport.play();
        self.requested_at = Some(Instant::now());
        self.open(media, next, at);
        self.set_state(gst::State::Playing);
    }

    /// Hands the track to the pipeline without making a sound. With a position it
    /// is paused there, otherwise it waits to be started.
    fn open(&mut self, media: Media, next: Option<Media>, at: Option<Nanoseconds>) {
        self.halt(gst::State::Ready);
        self.set_sink();
        self.parked = None;
        self.announce = true;
        lock(&self.slots).expected.push_back(media.clone());
        self.pipeline.set_property("uri", &media.uri);
        self.current = Some(media);
        {
            let mut snapshot = lock(&self.snapshot);
            snapshot.position = at.unwrap_or_default();
            snapshot.length = Nanoseconds::default();
            snapshot.start_latency = None;
            snapshot.decoder = None;
        }
        self.apply_volume();
        if let Some(at) = at {
            // A seek needs a prerolled pipeline.
            self.set_state(gst::State::Paused);
            let _ = self.pipeline.state(gst::ClockTime::from_seconds(5));
            self.seek_pipeline(at);
        }
        // Named last: a short file runs out while it prerolls, and its handover
        // would meet the seek.
        lock(&self.slots).next = next;
    }

    /// Opens the current track again, when its source is already gone or the
    /// pipeline fell over because of the follower. A paused track stays silent.
    fn reopen(&mut self, next: Option<Media>, at: Nanoseconds, announced: bool) {
        let Some(media) = self.current.clone() else {
            return;
        };
        if self.transport.state() == PlaybackState::Paused {
            self.open(media, next, Some(at));
        } else {
            self.start(media, next, Some(at));
        }
        self.announce = !announced;
    }

    /// Starts the pipeline, and opens it again first if the output had failed.
    fn play_pipeline(&mut self) {
        match self.parked.take() {
            Some(parked) => self.reopen(parked.next, parked.position, parked.announced),
            None => self.set_state(gst::State::Playing),
        }
    }

    fn choose_output(&mut self, key: Option<String>) {
        if self.monitor.is_none() || !self.chosen.choose(key) {
            return;
        }
        self.returning = None;
        self.move_stream();
    }

    /// Opens the current track again at its place, which brings it to the output
    /// that counts now. A lost output keeps it paused until the user plays on.
    fn move_stream(&mut self) {
        let loaded = matches!(
            self.transport.state(),
            PlaybackState::Playing | PlaybackState::Paused
        );
        // Otherwise the next start opens the pipeline anyway.
        let parked = (loaded && self.parked.is_none()).then(|| self.park());
        // Looked at while no stream is open: the old one on its old device would be
        // noted, and then missed there.
        self.outputs.start_over();
        let _ = self.check_outputs();
        if let Some(parked) = parked {
            self.reopen(parked.next, parked.position, parked.announced);
        }
    }

    /// Points the pipeline to the chosen output, or lets GStreamer find the default.
    /// Only while nothing plays, because a sink keeps its stream.
    fn set_sink(&mut self) {
        // A sink that names a device that is gone would fail.
        let device = self.chosen.present().map(str::to_owned);
        if let (Some(sink), Some(device)) = (&self.sink, &device) {
            // Every time, because `pulsesink` (seen in 1.28.10) takes over the device
            // the server moved it to, and would open the next stream there.
            sink.set_property("device", device);
            return;
        }
        if self.sink.is_none() && device.is_none() {
            return;
        }
        // Without the element the default is still better than silence.
        self.sink = device.and_then(|device| {
            gst::ElementFactory::make("pulsesink")
                .property("device", device)
                .build()
                .ok()
        });
        // The pipeline takes another sink only from here.
        self.set_state(gst::State::Null);
        self.pipeline.set_property("audio-sink", &self.sink);
    }

    /// The user wants sound now, on whatever output there is.
    fn accept_output(&mut self) {
        self.returning = None;
        if !self.transport.sink_present() {
            self.outputs.accept(Instant::now());
            self.transport.sink_returned();
        }
    }

    fn follow_outputs(&mut self) {
        if self.check_outputs() {
            self.move_stream();
        }
    }

    /// Returns whether the stream has to be moved to the chosen output, because that
    /// has come back.
    fn check_outputs(&mut self) -> bool {
        let Some(monitor) = &self.monitor else {
            return false;
        };
        let (mut devices, now) = (read_devices(monitor), Instant::now());
        let arrived = self.chosen.apply(&mut devices);
        let was_playing = self.transport.state() == PlaybackState::Playing;
        let stream = was_playing.then(|| stream_device(&self.pipeline)).flatten();
        let change = self.outputs.observe(&devices, now).or_else(|| {
            stream
                .as_deref()
                .and_then(|key| self.outputs.observe_stream(key, &devices, now))
        });
        gst::debug!(
            CAT,
            "stream on {stream:?}, change {change:?}, devices {devices:?}"
        );
        self.publish_output(&devices);
        match change {
            Some(OutputChange::Lost(output)) => {
                self.returning = None;
                self.chosen.lose();
                // Look once more, for the name of the output that counts now.
                self.outputs_changed.store(true, Ordering::Release);
                self.transport.sink_lost();
                if was_playing {
                    self.set_state(gst::State::Paused);
                    self.publish_state();
                    self.emit(EventKind::OutputLost { output });
                }
            }
            Some(OutputChange::Returned) => {
                // The new default says nothing about the stream. Playing now could
                // be heard on the device it is still on.
                let device = self.outputs.key().map(str::to_owned);
                match device.filter(|_| self.transport.resumes_with_sink()) {
                    Some(device) => {
                        self.returning = Some(Returning {
                            device,
                            since: Instant::now(),
                            reopened: false,
                        });
                    }
                    None => self.transport.sink_returned(),
                }
            }
            // The user played on elsewhere. The server moves only a stream back that
            // was opened for the device, so this does not wait for it.
            None => return arrived && self.transport.sink_present(),
        }
        false
    }

    /// Tells the window when the name or the list changed. It asks for nothing while
    /// it rests.
    fn publish_output(&self, devices: &[OutputDevice]) {
        let output = self.outputs.name().map(str::to_owned);
        let mut present: Vec<AudioOutput> = devices
            .iter()
            .map(|device| AudioOutput {
                key: device.key.clone(),
                name: device.name.clone(),
            })
            .collect();
        present.sort_by(|a, b| (&a.name, &a.key).cmp(&(&b.name, &b.key)));
        let name_before = std::mem::replace(&mut lock(&self.snapshot).output, output.clone());
        let list_before = std::mem::replace(&mut *lock(&self.present), present.clone());
        if name_before != output || list_before != present {
            self.emit(EventKind::OutputChanged { output });
        }
    }

    /// Resumes as soon as the paused stream is on the returned device.
    fn check_returning(&mut self) {
        let Some(returning) = &mut self.returning else {
            return;
        };
        let late = returning.since.elapsed() > MOVE_LIMIT;
        // After a failure there is no stream to wait for.
        if !returning.reopened && (late || self.parked.is_some()) {
            returning.reopened = true;
            returning.since = Instant::now();
            let parked = match self.parked.take() {
                Some(parked) => parked,
                None => self.park(),
            };
            self.reopen(parked.next, parked.position, parked.announced);
            return;
        }
        match stream_device(&self.pipeline) {
            Some(device) if device == returning.device => {
                self.returning = None;
                self.transport.sink_returned();
                self.set_state(gst::State::Playing);
                // Look once more, to note where the stream is from now on.
                self.outputs_changed.store(true, Ordering::Release);
                self.publish_state();
                self.emit(EventKind::OutputReturned);
            }
            device if late => {
                self.returning = None;
                let output = self.output_name(&device.unwrap_or_default());
                self.emit(EventKind::OutputElsewhere { output });
            }
            _ => {}
        }
    }

    /// The name on screen for a device key.
    fn output_name(&self, key: &str) -> String {
        self.monitor
            .iter()
            .flat_map(read_devices)
            .find(|device| device.key == key)
            .map_or_else(|| key.to_owned(), |device| device.name)
    }

    /// Closes the pipeline and keeps what is needed to go on later.
    fn park(&mut self) -> Parked {
        let next = {
            let mut slots = lock(&self.slots);
            let armed = if self.handed_over(&slots) {
                slots.expected.pop_back()
            } else {
                slots.next.take()
            };
            self.replacement.take().unwrap_or(armed)
        };
        let parked = Parked {
            next,
            position: lock(&self.snapshot).position,
            announced: self.started || !self.announce,
        };
        self.halt(gst::State::Null);
        parked
    }

    /// The sink reported an error. The track is not to blame, so it stays loaded.
    fn output_failed(&mut self, message: String) {
        if self.parked.is_some() || self.current.is_none() {
            return;
        }
        let parked = self.park();
        self.returning = None;
        self.chosen.lose();
        self.parked = Some(parked);
        self.transport.sink_lost();
        self.publish_state();
        self.emit(EventKind::OutputLost { output: message });
    }

    /// Whether the follower already left [`Slots::next`] for the pipeline.
    fn handed_over(&self, slots: &Slots) -> bool {
        slots.expected.len() > usize::from(!self.started)
    }

    /// Joins the streaming threads and forgets everything handed to them.
    fn halt(&mut self, state: gst::State) {
        self.finish_switching();
        self.set_state(state);
        self.bus.set_flushing(true);
        self.bus.set_flushing(false);
        *lock(&self.slots) = Slots::default();
        self.started = false;
        self.replacement = None;
        self.draining = None;
        self.wanted = None;
        self.group = None;
    }

    /// Lets a running handover finish and prevents a new one.
    ///
    /// Why: `uridecodebin3` (seen in 1.28.10) deadlocks when it is stopped while
    /// it switches sources. Its streaming thread holds the stream lock and wants
    /// the state lock, and the stopping thread the other way round.
    fn finish_switching(&self) {
        let begin = Instant::now();
        loop {
            {
                let mut slots = lock(&self.slots);
                slots.next = None;
                // The limit is for a follower that never gets as far as the switch.
                if slots.switching == 0 || begin.elapsed() > SWITCH_LIMIT {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn set_state(&self, state: gst::State) {
        // The reason for a failure arrives as an error message on the bus.
        let _ = self.pipeline.set_state(state);
    }

    fn set_next(&mut self, next: Option<Media>) {
        let mut slots = lock(&self.slots);
        if !self.handed_over(&slots) {
            slots.next = next;
        } else if slots.expected.back() == next.as_ref() {
            self.replacement = None;
        } else {
            self.replacement = Some(next);
        }
    }

    fn seek(&mut self, to: Nanoseconds) {
        // The latest seek counts, also over one that still waits.
        self.wanted = None;
        if !matches!(
            self.transport.state(),
            PlaybackState::Playing | PlaybackState::Paused
        ) {
            return;
        }
        let handed_over = {
            let slots = lock(&self.slots);
            self.handed_over(&slots)
                .then(|| slots.expected.back().cloned())
        };
        let to = Nanoseconds::from_nanos(to.get().max(0));
        if let Some(parked) = &mut self.parked {
            parked.position = to;
            lock(&self.snapshot).position = to;
            return;
        }
        // Why: GStreamer refuses a seek while it still works on the one before. When
        // the seek bar is dragged, the last position counts, so it is kept.
        if self.pipeline.state(gst::ClockTime::ZERO).0 == Ok(gst::StateChangeSuccess::Async) {
            self.wanted = Some(to);
            lock(&self.snapshot).position = to;
            return;
        }
        if let Some(armed) = handed_over {
            // The pipeline already left this track's source. Open it again.
            let next = self.replacement.take().unwrap_or(armed);
            self.reopen(next, to, self.started);
        } else {
            self.seek_pipeline(to);
            let armed = {
                let slots = lock(&self.slots);
                self.handed_over(&slots)
                    .then(|| slots.expected.back().cloned())
            };
            if let Some(next) = armed {
                // The handover began during the seek, so one of them may be lost.
                self.reopen(next, to, self.started);
            }
        }
        lock(&self.snapshot).position = to;
    }

    /// Makes up for a seek that came too early.
    fn seek_if_wanted(&mut self) {
        if self.wanted.is_some()
            && self.pipeline.state(gst::ClockTime::ZERO).0 != Ok(gst::StateChangeSuccess::Async)
        {
            if let Some(to) = self.wanted.take() {
                self.seek(to);
            }
        }
    }

    fn seek_pipeline(&self, to: Nanoseconds) {
        let target = gst::ClockTime::from_nseconds(u64::try_from(to.get()).unwrap_or(0));
        // A stream that cannot seek keeps playing, and the next position says so.
        let _ = self
            .pipeline
            .seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, target);
    }

    fn apply_volume(&self) {
        // The cubic curve GStreamer and PulseAudio use for volume sliders.
        self.pipeline.set_property("volume", self.volume.powi(3));
    }

    fn handle_message(&mut self, message: &gst::Message) {
        use gst::MessageView;
        match message.view() {
            MessageView::StreamStart(start) => self.stream_started(start.group_id()),
            MessageView::Eos(_) => self.track_ended(),
            MessageView::AsyncDone(_) => {
                if let Some(at) = self.requested_at.take() {
                    lock(&self.snapshot).start_latency = Some(at.elapsed());
                }
            }
            MessageView::DurationChanged(_) => self.refresh_length(),
            MessageView::Error(error) => {
                let error = error.error();
                if message.src().is_some_and(is_audio_sink) {
                    self.output_failed(error.to_string());
                } else {
                    let missing = self.missing_decoder.take();
                    // Also reported for a picture that nobody needs, and then the
                    // error is about something else.
                    let problem = match missing.filter(|_| lacks_plugin(&error)) {
                        Some(name) => Problem::MissingDecoder(name),
                        None => Problem::Other(error.to_string()),
                    };
                    self.failed(problem);
                }
            }
            MessageView::Element(element) => {
                if let Some(name) = element.structure().and_then(missing_decoder) {
                    self.missing_decoder = Some(name);
                }
                return;
            }
            _ => return,
        }
        self.publish_state();
    }

    fn stream_started(&mut self, group: Option<gst::GroupId>) {
        // After a seek the same track can report its start again. Every track is a
        // group of its own, so that is not mistaken for the follower.
        if self.started && group.is_some() && group == self.group {
            return;
        }
        self.group = group;
        if self.monitor.is_some() && plays_into_nothing(&self.pipeline) {
            self.output_failed("no audio output".to_owned());
            return;
        }
        let Some(media) = lock(&self.slots).expected.pop_front() else {
            return;
        };
        let gapless = self.started;
        if gapless {
            if let Some(replacement) = self.replacement.take() {
                match replacement {
                    Some(media) => self.start(media, None, None),
                    None => self.finish(),
                }
                return;
            }
            self.transport.preload(media.id.clone());
            let _ = self.transport.natural_end();
        }
        self.started = true;
        self.draining = None;
        let id = media.id.clone();
        self.current = Some(media);
        // A new sample rate renegotiates the sink, which can reset its volume.
        self.apply_volume();
        {
            let mut snapshot = lock(&self.snapshot);
            if gapless {
                snapshot.position = Nanoseconds::default();
            }
            snapshot.length = Nanoseconds::default();
            snapshot.decoder = decoder_plugin(&self.pipeline);
        }
        self.refresh_length();
        self.publish_state();
        if gapless || self.announce {
            self.emit(EventKind::Started { id, gapless });
        }
    }

    fn track_ended(&mut self) {
        let next = match self.replacement.take() {
            Some(replacement) => replacement,
            None => lock(&self.slots).next.take(),
        };
        match next {
            // Named too late for a handoff. It starts with a gap.
            Some(media) => self.start(media, None, None),
            None => self.finish(),
        }
    }

    fn finish(&mut self) {
        self.halt(gst::State::Ready);
        let _ = self.transport.natural_end();
        {
            let mut snapshot = lock(&self.snapshot);
            snapshot.position = snapshot.length;
        }
        self.publish_state();
        self.emit(EventKind::Finished);
    }

    fn failed(&mut self, problem: Problem) {
        // The pipeline takes a follower only after it has read all of the current
        // track, so with both in flight the error belongs to the follower.
        let armed = {
            let mut slots = lock(&self.slots);
            if self.handed_over(&slots) {
                // No switch follows an error.
                slots.switching = 0;
                slots.expected.pop_back()
            } else {
                None
            }
        };
        if let Some(next) = armed {
            // A follower named meanwhile still gets its turn.
            let follower = self.replacement.take().flatten();
            let position = lock(&self.snapshot).position;
            if self.started && self.pipeline.current_state() >= gst::State::Paused {
                // Corrupt data: the current track plays on, but no EOS will come.
                lock(&self.slots).next = follower;
                self.draining = Some(Drain {
                    position,
                    since: Instant::now(),
                });
            } else {
                // A file that cannot be opened drags the whole pipeline down.
                self.reopen(follower, position, self.started);
            }
            self.emit(EventKind::NextFailed {
                id: next.id,
                problem,
            });
            return;
        }
        if self.draining.is_some() {
            // Follow-up errors of the same failed preload.
            return;
        }
        let Some(media) = self.current.clone() else {
            return;
        };
        self.halt(gst::State::Null);
        self.transport.fail();
        self.publish_state();
        self.emit(EventKind::Failed {
            id: media.id,
            problem,
        });
    }

    fn refresh_position(&mut self) {
        if self.transport.state() != PlaybackState::Playing || !self.started {
            return;
        }
        if self.wanted.is_some() {
            // The position is still the one before the seek.
            return;
        }
        if let Some(position) = self.pipeline.query_position::<gst::ClockTime>() {
            lock(&self.snapshot).position = nanoseconds(position);
        }
        if lock(&self.snapshot).length.get() == 0 {
            self.refresh_length();
        }
        let position = lock(&self.snapshot).position;
        if let Some(drain) = &mut self.draining {
            if drain.position != position {
                drain.position = position;
                drain.since = Instant::now();
            } else if drain.since.elapsed() > DRAIN_LIMIT {
                self.track_ended();
                self.publish_state();
            }
        }
    }

    fn refresh_length(&self) {
        if let Some(length) = self.pipeline.query_duration::<gst::ClockTime>() {
            lock(&self.snapshot).length = nanoseconds(length);
        }
    }

    fn publish_state(&self) {
        let state = self.transport.state();
        let mut snapshot = lock(&self.snapshot);
        snapshot.generation = self.generation;
        snapshot.state = state;
        snapshot.loading = state == PlaybackState::Playing && !self.started;
    }

    fn emit(&self, kind: EventKind) {
        // The receiver is gone only while the program shuts down.
        let _ = self.events.send(Event {
            generation: self.generation,
            kind,
        });
    }
}

fn nanoseconds(time: gst::ClockTime) -> Nanoseconds {
    Nanoseconds::from_nanos(i64::try_from(time.nseconds()).unwrap_or(i64::MAX))
}

fn is_audio_sink(source: &gst::Object) -> bool {
    source
        .downcast_ref::<gst::Element>()
        .and_then(|element| element.factory())
        .and_then(|factory| factory.metadata("klass").map(str::to_owned))
        .is_some_and(|klass| klass.contains("Sink") && klass.contains("Audio"))
}

/// Without a sound server GStreamer falls back to a sink that discards samples.
fn plays_into_nothing(pipeline: &gst::Pipeline) -> bool {
    pipeline
        .iterate_recurse()
        .into_iter()
        .flatten()
        .filter_map(|element| element.factory())
        .any(|factory| factory.name() == "fakesink")
}

/// The part of `gstreamer-pbutils` that is needed, without another library.
fn missing_decoder(structure: &gst::StructureRef) -> Option<String> {
    (structure.name() == "missing-plugin")
        .then(|| structure.get::<String>("name").ok())
        .flatten()
}

fn lacks_plugin(error: &gst::glib::Error) -> bool {
    error.matches(gst::CoreError::MissingPlugin) || error.matches(gst::StreamError::CodecNotFound)
}

/// Cargo cannot see host plugins, so the one that decodes is recorded here.
fn decoder_plugin(pipeline: &gst::Pipeline) -> Option<String> {
    pipeline
        .iterate_recurse()
        .into_iter()
        .flatten()
        .filter_map(|element| element.factory())
        .find(|factory| {
            factory
                .metadata("klass")
                .is_some_and(|klass| klass.contains("Decoder") && klass.contains("Audio"))
        })
        .and_then(|factory| factory.plugin())
        .map(|plugin| plugin.plugin_name().to_string())
}
