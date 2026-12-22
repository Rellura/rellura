# ADR 0003 — Output profiles, the exclusive proof, and the UI gate

`Adaptive` is the default. It uses the system sink, opens nothing exclusive, and
needs no device choice. Another program can still make sound.

Bluetooth never keeps `NativeExclusive`, `AdaptedExclusive`, or `DsdPassthrough`.
The active profile becomes `Adaptive`. When the request was `NativeExclusive`,
the Now Playing line adds the single word `System` next to the device name.
Rate and the conversion stay in the advanced settings.

## NativeExclusive proof

The profile holds only when both are true:

- the negotiated sink caps equal the source caps (rate, channels, sample format);
- the graph contains no resampler, volume, equalizer, or ReplayGain element.

A graph that merely lacks those names still fails when the caps differ, because
`decodebin` or the sink can convert behind the list.

## UI gate

The window waits on five scenarios: system default without a device choice,
a non-exclusive pipeline, Bluetooth refusing `NativeExclusive`, sink loss pausing,
sink return resuming. A two-hour gapless soak does not open this gate by itself.

## Codecs

`cargo deny` checks the Cargo graph (`deny.toml`). The engine records the
GStreamer plugin that decoded the stream. That plugin is a host boundary and
is not visible to `cargo deny`.
