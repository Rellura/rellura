# player-engine-gst

Owns the `playbin3` pipeline on one thread. Tests run real pipelines.

Allowed: `crates/engine-gst`, `crates/core`.

The player has no UI type. GStreamer callbacks touch only `Slots`. Position leaves the thread at most 30 times a second.
