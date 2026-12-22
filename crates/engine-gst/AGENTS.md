# player-engine-gst

Builds the GStreamer launch line and steps the audio mailbox.

Allowed: `crates/engine-gst`, `crates/core`.

The mailbox has no UI type. Position leaves the thread at most 30 times a second.
