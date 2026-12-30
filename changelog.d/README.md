# Changelog fragments

A change that users notice adds one file here instead of editing
`CHANGELOG.md`, so two pull requests do not conflict there. Name it after the
branch, for example `changelog.d/select-tracks.md`:

```markdown
### Added

- Several tracks can be selected.
```

Use the headings of [Keep a Changelog](https://keepachangelog.com). Before a
release, the maintainer moves the entries into `CHANGELOG.md` and deletes the
files. `scripts/release-notes.sh` refuses while one is left.
