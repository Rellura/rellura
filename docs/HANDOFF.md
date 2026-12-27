# Where things stand

27 December 2026. Step 1 of the plan (ready for the public) is done. Of step 2
(GitHub and CI) only the issues are missing: the open points below move there,
and then they replace this file. The repository is public at
<https://github.com/Rellura/rellura>.

Changes reach `main` only through pull requests with green `check` and `signoff`,
also for the maintainer. This was tried: #7 (a mistake), #8 (no sign-off), and a
direct push were all refused. The first nightly run on other systems
was green.

## Decided

- Name: Rellura. Only a dark design. Titles are tidied on screen only.
- Publisher: DB-RAG UG (haftungsbeschränkt).
- Home: the GitHub organisation <https://github.com/Rellura>. The company has its
  own, `db-rag`.
- Application id: `io.github.rellura.Rellura`. The account part stays lower case,
  as in a domain. The id is in `packaging/`, `scripts/install.sh`, and `gui.rs`.
- The maintainer found no entry for the name in TMview and DPMAregister, and has
  read the README.

## Open

- Test with real Bluetooth headphones, and look at the contrast in a bright and
  a dark room.
- The two-hour run ended with 7 dropouts (555 ms). Repeat it with the laptop
  kept awake. Until then "without a dropout" in ADR 0001 is not proven.
- A folder can only be added in the terminal. The window should offer it.
- Database upgrades only work from version 0 to 1. Playlists need a chain.
- An M3U that cannot be read, or is not UTF-8, gives an empty list without a word.
- Without `pipewire-gstreamer` the return of headphones is not noticed. Probably
  the PulseAudio source of GStreamer keeps an outdated default. The package is in
  the README. Packages have to require it, and the player could say so.
