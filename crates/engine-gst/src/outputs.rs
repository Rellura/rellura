// SPDX-License-Identifier: GPL-3.0-or-later
//! Which output the music is on, and whether it is still there.
//!
//! When a device disappears, the sound server moves the stream to the next one.
//! Pulled headphones would continue on the speakers, so the player has to notice.

use std::time::{Duration, Instant};

use gstreamer as gst;
use gstreamer::prelude::*;

/// The default can move to the next output shortly before the old one is gone.
/// Within this time the two belong together.
const LEAVING: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutputDevice {
    /// Stable while the device exists. The name on screen is not unique.
    pub key: String,
    pub name: String,
    pub is_default: bool,
    /// How many device sources list it. See [`read_devices`].
    pub listed_by: usize,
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
    lost: Option<OutputDevice>,
}

/// A device is gone as soon as one source drops it, because another may never do so.
fn is_gone(device: &OutputDevice, devices: &[OutputDevice]) -> bool {
    let listed_by = devices
        .iter()
        .find(|known| known.key == device.key)
        .map_or(0, |known| known.listed_by);
    listed_by < device.listed_by
}

impl OutputWatch {
    /// Compares the devices with the last look. `now` is passed in for the tests.
    pub fn observe(&mut self, devices: &[OutputDevice], now: Instant) -> Option<OutputChange> {
        let default = devices.iter().find(|device| device.is_default).cloned();
        if let Some(lost) = &self.lost {
            // Only as the default again: a device that is merely present would
            // leave the music on the speakers.
            let back = default.as_ref().is_some_and(|d| d.key == lost.key);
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
        if let Some(gone) = gone {
            self.default = default;
            let name = gone.name.clone();
            self.lost = Some(gone);
            return Some(OutputChange::Lost(name));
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

    /// The user plays on whatever is the default now.
    pub fn accept(&mut self) {
        self.lost = None;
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
        match found.iter_mut().find(|known| known.key == key) {
            Some(known) => known.listed_by += 1,
            None => found.push(OutputDevice {
                key,
                name: device.display_name().to_string(),
                is_default: properties.get::<bool>("is-default").unwrap_or(false),
                listed_by: 1,
            }),
        }
    }
    found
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
        watch.accept();
        assert_eq!(
            watch.observe(&devices(&[("usb", 1), ("pc", 2)], "usb"), now),
            None
        );
        assert_eq!(watch.name(), Some("USB"));
    }
}
