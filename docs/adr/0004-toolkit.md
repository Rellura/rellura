# ADR 0004 — One toolkit

The shell uses one toolkit. Slint and gtk4-rs are not both built.

The prototype is Slint. gtk4-rs is not linked.

`ListView` draws only the visible rows of the collection. Search, arrows,
Enter, space, and n/p are handled from the keyboard. Playback is a
`gst-launch` process, so the window does not wait on the audio pipeline.
