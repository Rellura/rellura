# Where things stand

27 December 2026. Steps 1 (ready for the public) and 2 (GitHub and CI) of the
plan are done. The repository is public at <https://github.com/Rellura/rellura>.
Step 3 is running: contributions and version 0.1.0, see
[ROADMAP.md](../ROADMAP.md). It takes five pull requests:

1. Code of conduct and issue forms: done.
2. Add a folder from the window (#10): next.
3. Notice returning headphones without the PipeWire plugin (#13).
4. Packages for Fedora and Debian.
5. A release from a tag.

Before the release, the two-hour run has to pass (#14).

Changes reach `main` only through pull requests with green `check` and `signoff`,
also for the maintainer. This was tried: #7 (a mistake), #8 (no sign-off), and a
direct push were all refused. The first nightly run on other systems was
green.

## Decided

- Name: Rellura. Only a dark design. Titles are tidied on screen only.
- Publisher: DB-RAG UG (haftungsbeschränkt).
- Home: the GitHub organisation <https://github.com/Rellura>. The company has its
  own, `db-rag`.
- Application id: `io.github.rellura.Rellura`. The account part stays lower case,
  as in a domain. The id is in `packaging/`, `scripts/install.sh`, and `gui.rs`.
- The maintainer found no entry for the name in TMview and DPMAregister, and has
  read the README.
- Complaints about conduct go to `conduct@db-rag.de`.

## Open

See the [issues](https://github.com/Rellura/rellura/issues). Playlists need #11
and #12 first, and packages need #13. `deny.toml` holds an exception for a
security advisory that has to go again, see #19.
