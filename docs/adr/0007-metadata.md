# ADR 0007 — Metadata from the internet

Many collections lack covers, years, or album names. Rellura may fetch them.
This changes ADR 0006 in one point: tag editing was left out, and the part
described here moves in. Editing tags by hand stays out.

## Asking the internet

- Only when the user asks for it, for one track, several, or all.
- Only sources in a registry in this repository. It names each source, its
  addresses, what it delivers, its license, and its request limit.
- Every other address is refused, also after a redirect. A new source needs a
  pull request.

## Keeping the result

- What is found goes into the data folder of Rellura first. The music files stay
  as they are.
- It is written into the files only after a second question that shows the old and
  the new values. It can be undone.
- Rellura never renames a file, and never moves one by itself.

Until this is built, Rellura writes to no music file. `README.md` and
`CONTRIBUTING.md` say so, and change together with the code.

## Why

A player that asks any address, or changes files unasked, cannot be trusted. The
registry shows in one place whom Rellura talks to. The path of a file is also its
identity in the collection, so a new name would break playlists.
