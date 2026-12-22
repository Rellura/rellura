// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a decoded sample came from.
//!
//! `cargo deny` covers crates. A GStreamer plugin loaded from the host is a
//! second boundary, recorded per stream.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodecBoundary<'a> {
    /// The Cargo graph checked by `cargo deny`. This does not include host plugins.
    CargoGraph,
    /// The plugin that actually produced PCM for this stream.
    HostPlugin(&'a str),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DecoderLog {
    plugin: Option<String>,
}

impl DecoderLog {
    pub fn record_plugin(&mut self, name: impl Into<String>) {
        self.plugin = Some(name.into());
    }

    pub fn plugin(&self) -> Option<&str> {
        self.plugin.as_deref()
    }

    #[must_use]
    pub fn boundary(&self) -> CodecBoundary<'_> {
        match self.plugin.as_deref() {
            Some(name) => CodecBoundary::HostPlugin(name),
            None => CodecBoundary::CargoGraph,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_plugin_is_outside_the_cargo_graph() {
        let mut log = DecoderLog::default();
        assert_eq!(log.boundary(), CodecBoundary::CargoGraph);
        log.record_plugin("gst-libav");
        assert_eq!(log.plugin(), Some("gst-libav"));
        assert_eq!(log.boundary(), CodecBoundary::HostPlugin("gst-libav"));
    }
}
