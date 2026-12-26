# Where things stand

24 December 2026, branch `public-readiness`, nothing is published. Step 1 of the
plan (ready for the public) is done except for the points below. Step 2 is the
GitHub repository and CI. Once issues exist there, they replace this file.

## Decided

- Name: Rellura. Only a dark design. Titles are tidied on screen only.
- Publisher: DB-RAG UG (haftungsbeschränkt).
- Home: the GitHub organisation <https://github.com/Rellura>. The company has its
  own, `db-rag`.
- Application id: `io.github.rellura.Rellura`. The account part stays lower case,
  as in a domain. The id is in `packaging/`, `scripts/install.sh`, and `gui.rs`.

## Before the first push, for the maintainer

- Search the name in TMview and DPMAregister, classes 9, 41, and 42.
- Grant the company the rights to use the code, in writing.
- Replace the private e-mail address in the history with the noreply address.
  Rewriting history needs a clear yes.
- Read the "Made with AI" section in the README: it speaks for you.

## Open

- Test with real Bluetooth headphones, and look at the contrast in a bright and
  a dark room.
- The two-hour run ended with 7 dropouts (555 ms). Repeat it with the laptop
  kept awake. Until then "without a dropout" in ADR 0001 is not proven.
- A folder can only be added in the terminal. The window should offer it.
- Database upgrades only work from version 0 to 1. Playlists need a chain.
- An M3U that cannot be read, or is not UTF-8, gives an empty list without a word.
