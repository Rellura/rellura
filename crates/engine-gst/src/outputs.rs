// SPDX-License-Identifier: GPL-3.0-or-later
//! Which output the music is on, and whether it is still there.
//!
//! When a device disappears, the sound server moves the stream to the next one.
//! Pulled headphones would continue on the speakers, so the player has to notice.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gstreamer as gst;
use gstreamer::prelude::*;

/// The default can move to the next output shortly before the old one is gone.
/// Within this time the two belong together.
const LEAVING: Duration = Duration::from_millis(500);

/// A device that appeared this recently took over because it was plugged in,
/// not because another one failed.
const ARRIVING: Duration = Duration::from_secs(5);

/// After the user plays on elsewhere, the lost device can take this long to go,
/// and the stream to leave it. That is not another loss.
const SETTLING: Duration = Duration::from_secs(2);

/// PipeWire and PulseAudio offer this sink, "Dummy Output", when no other is left.
/// It discards the sound, so it counts as no output.
const NO_OUTPUT: &str = "auto_null";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutputDevice {
    /// Stable while the device exists. The name on screen is not unique.
    pub key: String,
    pub name: String,
    pub is_default: bool,
    /// How many device sources list it. See [`read_devices`].
    pub listed_by: usize,
    /// Bluetooth or USB, so it can be switched off or pulled at any time.
    pub removable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OutputChange {
    Lost(String),
    Returned,
}

#[derive(Debug, Default)]
pub(crate) struct OutputWatch {
    default: Option<OutputDevice>,
    /// The default before the current one, and when it stopped being it.
    left: Option<(OutputDevice, Instant)>,
    /// Set from the loss until the device is back or the user plays on.
    lost: Option<Lost>,
    /// When each present device was first seen. Those of the first look have no time.
    seen: HashMap<String, Option<Instant>>,
    /// Where the stream was heard last.
    stream: Option<OutputDevice>,
    /// The lost device the user chose to play on without. See [`SETTLING`].
    abandoned: Option<(String, Instant)>,
}

#[derive(Debug)]
struct Lost {
    device: OutputDevice,
    /// The fewest sources that listed it since the loss.
    remaining: usize,
    /// Another device was the default since the loss.
    replaced: bool,
}

fn listed_by(key: &str, devices: &[OutputDevice]) -> usize {
    devices
        .iter()
        .find(|known| known.key == key)
        .map_or(0, |known| known.listed_by)
}

/// A device is gone as soon as one source drops it, because another may never do so.
fn is_gone(device: &OutputDevice, devices: &[OutputDevice]) -> bool {
    listed_by(&device.key, devices) < device.listed_by
}

impl OutputWatch {
    /// Compares the devices with the last look. `now` is passed in for the tests.
    pub fn observe(&mut self, devices: &[OutputDevice], now: Instant) -> Option<OutputChange> {
        self.note_arrivals(devices, now);
        let default = devices.iter().find(|device| device.is_default).cloned();
        if let Some(lost) = &mut self.lost {
            // Only as the default again: a device that is merely present would
            // leave the music on the speakers. A source can also keep a dead device
            // as an outdated default, so something must have changed since the loss.
            let listed = listed_by(&lost.device.key, devices);
            let is_default = default.as_ref().is_some_and(|d| d.key == lost.device.key);
            let back = is_default && (lost.replaced || listed > lost.remaining);
            lost.remaining = lost.remaining.min(listed);
            lost.replaced |= default.is_some() && !is_default;
            self.default = default;
            return back.then(|| {
                self.lost = None;
                OutputChange::Returned
            });
        }
        let previous = self.default.take();
        let left = self
            .left
            .take()
            .filter(|(_, since)| now.duration_since(*since) < LEAVING);
        let gone = previous
            .iter()
            .chain(left.iter().map(|(device, _)| device))
            .find(|device| is_gone(device, devices))
            .cloned();
        // Headphones that are switched off can stay listed for a while after the
        // server moved on. Waiting for them to go would play on the speakers.
        let left_behind = previous.as_ref().filter(|old| {
            old.removable
                && default
                    .as_ref()
                    .is_some_and(|new| new.key != old.key && !self.is_arriving(&new.key, now))
        });
        let lost = gone
            .or_else(|| left_behind.cloned())
            .filter(|device| self.was_heard_on(device, now));
        if let Some(gone) = lost {
            return Some(self.lose(gone, default, devices));
        }
        self.left = match (previous, &default) {
            (Some(old), Some(new)) if old.key != new.key => Some((old, now)),
            // No default for a moment: remember the last one.
            (Some(old), None) => {
                self.default = Some(old);
                return None;
            }
            _ => left,
        };
        self.default = default;
        None
    }

    /// Compares where the stream is heard with the last look. This holds even when
    /// the list of devices is outdated. Only for a stream that plays.
    pub fn observe_stream(
        &mut self,
        key: &str,
        devices: &[OutputDevice],
        now: Instant,
    ) -> Option<OutputChange> {
        if self.is_abandoned(key, now) {
            return None;
        }
        self.abandoned = None;
        let here = devices.iter().find(|device| device.key == key).cloned();
        let before = self.stream.take();
        self.stream = here;
        let before = before.filter(|old| old.key != key && old.removable)?;
        if self.lost.is_some() || self.is_arriving(key, now) {
            return None;
        }
        let default = self.default.take();
        Some(self.lose(before, default, devices))
    }

    /// Losing a device matters only when the music was on it. Unknown counts as yes.
    fn was_heard_on(&self, device: &OutputDevice, now: Instant) -> bool {
        !self.is_abandoned(&device.key, now)
            && self
                .stream
                .as_ref()
                .is_none_or(|stream| stream.key == device.key)
    }

    fn is_abandoned(&self, key: &str, now: Instant) -> bool {
        self.abandoned
            .as_ref()
            .is_some_and(|(old, since)| old == key && now.duration_since(*since) < SETTLING)
    }

    fn lose(
        &mut self,
        device: OutputDevice,
        default: Option<OutputDevice>,
        devices: &[OutputDevice],
    ) -> OutputChange {
        let name = device.name.clone();
        self.lost = Some(Lost {
            remaining: listed_by(&device.key, devices),
            replaced: default.as_ref().is_some_and(|d| d.key != device.key),
            device,
        });
        self.default = default;
        self.stream = None;
        OutputChange::Lost(name)
    }

    fn note_arrivals(&mut self, devices: &[OutputDevice], now: Instant) {
        let first_look = self.seen.is_empty();
        self.seen
            .retain(|key, _| devices.iter().any(|device| device.key == *key));
        for device in devices {
            self.seen
                .entry(device.key.clone())
                .or_insert((!first_look).then_some(now));
        }
    }

    fn is_arriving(&self, key: &str, now: Instant) -> bool {
        self.seen
            .get(key)
            .copied()
            .flatten()
            .is_some_and(|since| now.duration_since(since) < ARRIVING)
    }

    /// The user moves the music. What was heard where before says nothing any more,
    /// and leaving the old device is no loss.
    pub fn start_over(&mut self) {
        *self = Self {
            seen: std::mem::take(&mut self.seen),
            ..Self::default()
        };
    }

    /// The user plays on whatever is the default now.
    pub fn accept(&mut self, now: Instant) {
        self.abandoned = self.lost.take().map(|lost| (lost.device.key, now));
        self.stream = None;
    }

    /// Key of the current default.
    pub fn key(&self) -> Option<&str> {
        self.default.as_ref().map(|device| device.key.as_str())
    }

    pub fn name(&self) -> Option<&str> {
        self.default.as_ref().map(|device| device.name.as_str())
    }
}

/// Where the server plays the open stream right now. `None` when the sink cannot
/// tell, or when no stream is open.
pub(crate) fn stream_device(pipeline: &gst::Pipeline) -> Option<String> {
    pipeline
        .iterate_recurse()
        .into_iter()
        .flatten()
        .find(|element| element.find_property("current-device").is_some())
        .and_then(|sink| sink.property::<Option<String>>("current-device"))
        .filter(|device| !device.is_empty())
}

/// Whether the devices tell which output is the default right now.
///
/// Only the source from the package `pipewire-gstreamer` does. The PulseAudio one
/// (seen in GStreamer 1.28.10) asks for the default only when a device comes or
/// goes, and is told the old one, because the server moves on a moment later. So a
/// returned device never looks like the default.
pub(crate) fn default_is_current() -> bool {
    gst::DeviceProviderFactory::find("pipewiredeviceprovider").is_some()
}

/// Outputs of the sound server.
///
/// On PipeWire two sources list the same devices, and each has a flaw
/// (GStreamer 1.28): the PulseAudio one can keep an outdated default, and the
/// PipeWire one can keep a device that was unplugged a second time. So the
/// default comes from PipeWire where it exists, and `listed_by` lets
/// [`OutputWatch`] notice that either one dropped a device.
///
/// Bare ALSA cards are left out: they have no default, and playback does not use them.
pub(crate) fn read_devices(monitor: &gst::DeviceMonitor) -> Vec<OutputDevice> {
    let mut found: Vec<OutputDevice> = Vec::new();
    // PipeWire first, so its default is the one that is kept.
    let mut devices: Vec<gst::Device> = monitor.devices().into_iter().collect();
    devices.sort_by_key(|device| device.type_().name() != "GstPipeWireDevice");
    for device in devices {
        let Some(properties) = device.properties() else {
            continue;
        };
        let Ok(key) = properties.get::<String>("node.name") else {
            continue;
        };
        if key == NO_OUTPUT {
            continue;
        }
        match found.iter_mut().find(|known| known.key == key) {
            Some(known) => known.listed_by += 1,
            None => found.push(OutputDevice {
                key,
                name: device.display_name().to_string(),
                is_default: properties.get::<bool>("is-default").unwrap_or(false),
                listed_by: 1,
                removable: is_removable(&properties),
            }),
        }
    }
    found
}

/// The output chosen in the player, and whether it is there.
#[derive(Debug, Default)]
pub(crate) struct Chosen {
    key: Option<String>,
    there: bool,
    /// How many sources list it. One that keeps a dead device would hide that it is
    /// gone, so a change counts, as in [`OutputWatch`].
    listed_by: usize,
}

impl Chosen {
    /// `None` follows the system. Returns false when nothing changes. Choosing a lost
    /// output again tries it again.
    pub fn choose(&mut self, key: Option<String>) -> bool {
        if self.key == key && (self.there || key.is_none()) {
            return false;
        }
        *self = Self {
            key,
            ..Self::default()
        };
        true
    }

    /// Makes the chosen output the default for [`OutputWatch`] while it is there. So
    /// it is lost and comes back by the same rules. While it is gone, the default of
    /// the system counts. Returns whether it has just come.
    pub fn apply(&mut self, devices: &mut [OutputDevice]) -> bool {
        let Some(key) = self.key.as_deref() else {
            return false;
        };
        let listed_by = listed_by(key, devices);
        let was_there = self.there;
        self.there = match listed_by.cmp(&self.listed_by) {
            Ordering::Less => false,
            Ordering::Equal => was_there,
            Ordering::Greater => true,
        };
        self.listed_by = listed_by;
        if self.there {
            for device in devices {
                device.is_default = device.key == key;
            }
        }
        self.there && !was_there
    }

    /// The music was lost there. Headphones that are switched off can stay listed, so
    /// it counts as gone until a source lists it anew.
    pub fn lose(&mut self) {
        self.there = false;
    }

    /// Its key, while it is there.
    pub fn present(&self) -> Option<&str> {
        self.key.as_deref().filter(|_| self.there)
    }
}

fn is_removable(properties: &gst::StructureRef) -> bool {
    let is = |field: &str, values: &[&str]| {
        properties
            .get::<String>(field)
            .is_ok_and(|value| values.contains(&value.as_str()))
    };
    is("device.bus", &["usb", "bluetooth"]) || is("device.api", &["bluez5"])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each device as key and number of sources that list it.
    fn devices(keys: &[(&str, usize)], default: &str) -> Vec<OutputDevice> {
        keys.iter()
            .map(|(key, listed_by)| OutputDevice {
                key: (*key).to_owned(),
                name: key.to_uppercase(),
                is_default: *key == default,
                listed_by: *listed_by,
                removable: key.starts_with("bt"),
            })
            .collect()
    }

    fn lost_usb() -> Option<OutputChange> {
        Some(OutputChange::Lost("USB".into()))
    }

    #[test]
    fn a_removed_default_is_lost_even_when_another_took_over() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        assert_eq!(
            watch.observe(&devices(&[("usb", 2), ("pc", 2)], "usb"), now),
            None
        );
        assert_eq!(watch.name(), Some("USB"));
        assert_eq!(watch.observe(&devices(&[("pc", 2)], "pc"), now), lost_usb());
        assert_eq!(watch.observe(&devices(&[("pc", 2)], "pc"), now), None);
    }

    #[test]
    fn one_source_that_keeps_a_dead_device_does_not_hide_the_loss() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        watch.observe(&devices(&[("usb", 2), ("pc", 2)], "usb"), now);
        assert_eq!(
            watch.observe(&devices(&[("usb", 2), ("pc", 2)], "pc"), now),
            None
        );
        let soon = now + Duration::from_millis(50);
        assert_eq!(
            watch.observe(&devices(&[("usb", 1), ("pc", 2)], "pc"), soon),
            lost_usb()
        );
    }

    #[test]
    fn a_moment_without_a_default_does_not_hide_the_loss() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        watch.observe(&devices(&[("usb", 2), ("pc", 2)], "usb"), now);
        assert_eq!(
            watch.observe(&devices(&[("usb", 2), ("pc", 2)], ""), now),
            None
        );
        assert_eq!(watch.observe(&devices(&[("pc", 2)], ""), now), lost_usb());
    }

    #[test]
    fn it_returns_only_once_it_is_the_default_again() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        watch.observe(&devices(&[("usb", 2), ("pc", 2)], "usb"), now);
        watch.observe(&devices(&[("pc", 2)], "pc"), now);
        assert_eq!(
            watch.observe(&devices(&[("usb", 1), ("pc", 2)], "pc"), now),
            None
        );
        assert_eq!(
            watch.observe(&devices(&[("usb", 1), ("pc", 2)], "usb"), now),
            Some(OutputChange::Returned)
        );
        // The second source lists it a moment later.
        assert_eq!(
            watch.observe(&devices(&[("usb", 2), ("pc", 2)], "usb"), now),
            None
        );
    }

    #[test]
    fn choosing_another_default_and_unplugging_the_old_one_later_is_no_loss() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        watch.observe(&devices(&[("usb", 2), ("pc", 2)], "usb"), now);
        assert_eq!(
            watch.observe(&devices(&[("usb", 2), ("pc", 2)], "pc"), now),
            None
        );
        let later = now + Duration::from_secs(5);
        assert_eq!(watch.observe(&devices(&[("pc", 2)], "pc"), later), None);
    }

    #[test]
    fn after_playing_on_elsewhere_the_old_device_does_not_matter() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        watch.observe(&devices(&[("usb", 2), ("pc", 2)], "usb"), now);
        watch.observe(&devices(&[("pc", 2)], "pc"), now);
        watch.accept(now);
        assert_eq!(
            watch.observe(&devices(&[("usb", 1), ("pc", 2)], "usb"), now),
            None
        );
        assert_eq!(watch.name(), Some("USB"));
    }

    fn lost_bt() -> Option<OutputChange> {
        Some(OutputChange::Lost("BT".into()))
    }

    #[test]
    fn headphones_that_stay_listed_are_lost_when_the_default_moves_on() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        watch.observe(&devices(&[("bt", 2), ("pc", 2)], "bt"), now);
        let moved = devices(&[("bt", 2), ("pc", 2)], "pc");
        assert_eq!(watch.observe(&moved, now), lost_bt());
        // They disappear seconds later, and come back.
        let gone = devices(&[("pc", 2)], "pc");
        assert_eq!(watch.observe(&gone, now + Duration::from_secs(4)), None);
        let back = devices(&[("bt", 1), ("pc", 2)], "bt");
        assert_eq!(
            watch.observe(&back, now + Duration::from_secs(9)),
            Some(OutputChange::Returned)
        );
    }

    #[test]
    fn an_outdated_default_is_not_taken_for_a_return() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        watch.observe(&devices(&[("bt", 2), ("pc", 2)], "bt"), now);
        // One source drops the headphones, the other keeps them as the default.
        let stale = devices(&[("bt", 1), ("pc", 2)], "bt");
        assert_eq!(watch.observe(&stale, now), lost_bt());
        assert_eq!(watch.observe(&stale, now), None);
        assert_eq!(
            watch.observe(&devices(&[("bt", 2), ("pc", 2)], "bt"), now),
            Some(OutputChange::Returned)
        );
    }

    #[test]
    fn a_stream_that_leaves_the_headphones_is_enough() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        let list = devices(&[("bt", 2), ("pc", 2)], "bt");
        watch.observe(&list, now);
        assert_eq!(watch.observe_stream("bt", &list, now), None);
        assert_eq!(watch.observe_stream("pc", &list, now), lost_bt());
        assert_eq!(watch.observe_stream("pc", &list, now), None);
    }

    #[test]
    fn a_device_that_was_just_plugged_in_may_take_over() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        watch.observe(&devices(&[("bt", 2)], "bt"), now);
        watch.observe(&devices(&[("bt", 2), ("bt2", 1)], "bt"), now);
        let soon = now + Duration::from_secs(1);
        let list = devices(&[("bt", 2), ("bt2", 2)], "bt2");
        assert_eq!(watch.observe(&list, soon), None);
        assert_eq!(watch.observe_stream("bt2", &list, soon), None);
    }

    #[test]
    fn a_late_disappearance_after_playing_on_is_no_second_loss() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        watch.observe(&devices(&[("bt", 2), ("pc", 2)], "bt"), now);
        let stale = devices(&[("bt", 1), ("pc", 2)], "bt");
        assert_eq!(watch.observe(&stale, now), lost_bt());
        watch.accept(now);
        // The server has not moved the stream yet.
        assert_eq!(watch.observe(&stale, now), None);
        assert_eq!(watch.observe_stream("bt", &stale, now), None);
        let gone = devices(&[("pc", 2)], "pc");
        assert_eq!(watch.observe(&gone, now), None);
        // The speakers are where the music is now, so losing those counts again.
        assert_eq!(watch.observe_stream("pc", &gone, now), None);
        assert_eq!(
            watch.observe(&devices(&[("hdmi", 2)], "hdmi"), now),
            Some(OutputChange::Lost("PC".into()))
        );
    }

    #[test]
    fn a_chosen_device_counts_as_the_default_while_it_is_there() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        let mut chosen = Chosen::default();
        assert!(chosen.choose(Some("usb".into())));
        let mut look = |keys: &[(&str, usize)], default: &str| {
            let mut list = devices(keys, default);
            chosen.apply(&mut list);
            watch.observe(&list, now)
        };
        assert_eq!(look(&[("usb", 2), ("pc", 2), ("tv", 2)], "pc"), None);
        assert_eq!(look(&[("usb", 2), ("pc", 2), ("tv", 2)], "tv"), None);
        assert_eq!(look(&[("pc", 2), ("tv", 2)], "tv"), lost_usb());
        assert_eq!(
            look(&[("usb", 1), ("pc", 2), ("tv", 2)], "tv"),
            Some(OutputChange::Returned),
            "without being the default of the system"
        );
        assert_eq!(look(&[("usb", 2), ("pc", 2)], "pc"), None);
        // One source keeps it although it is gone.
        assert_eq!(look(&[("usb", 1), ("pc", 2)], "pc"), lost_usb());
        assert_eq!(look(&[("usb", 1), ("pc", 2)], "pc"), None);
        assert_eq!(
            look(&[("usb", 2), ("pc", 2)], "pc"),
            Some(OutputChange::Returned)
        );
    }

    #[test]
    fn a_lost_choice_that_is_still_listed_does_not_count() {
        let mut chosen = Chosen::default();
        chosen.choose(Some("bt".into()));
        let look = |chosen: &mut Chosen, listed_by| {
            let mut list = devices(&[("bt", listed_by), ("pc", 2)], "pc");
            chosen.apply(&mut list);
            list.into_iter().find(|d| d.is_default).unwrap().key
        };
        assert_eq!(look(&mut chosen, 2), "bt");
        chosen.lose();
        assert_eq!(look(&mut chosen, 2), "pc");
        assert_eq!(look(&mut chosen, 1), "pc");
        assert_eq!(look(&mut chosen, 2), "bt", "it is back");
        chosen.lose();
        assert_eq!(look(&mut chosen, 2), "pc");
        assert!(chosen.choose(Some("bt".into())), "the user wants it again");
        assert_eq!(look(&mut chosen, 2), "bt");
        assert!(!chosen.choose(Some("bt".into())));
    }

    #[test]
    fn moving_the_music_away_from_headphones_is_no_loss() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        let mut list = devices(&[("bt", 2), ("pc", 2)], "bt");
        watch.observe(&list, now);
        watch.observe_stream("bt", &list, now);
        watch.start_over();
        let mut chosen = Chosen::default();
        chosen.choose(Some("pc".into()));
        chosen.apply(&mut list);
        assert_eq!(watch.observe(&list, now), None);
        assert_eq!(watch.observe_stream("pc", &list, now), None);
    }

    #[test]
    fn music_moves_from_the_speakers_to_headphones_without_a_pause() {
        let now = Instant::now();
        let mut watch = OutputWatch::default();
        watch.observe(&devices(&[("bt", 2), ("pc", 2)], "pc"), now);
        let list = devices(&[("bt", 2), ("pc", 2)], "bt");
        assert_eq!(watch.observe_stream("pc", &list, now), None);
        assert_eq!(watch.observe(&list, now), None);
        assert_eq!(watch.observe_stream("bt", &list, now), None);
    }
}
