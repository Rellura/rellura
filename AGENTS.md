# Rules for agents

Read [docs/HANDOFF.md](docs/HANDOFF.md) for the current state and
[ARCHITECTURE.md](ARCHITECTURE.md) for the parts. Each crate has an `AGENTS.md`
with its limits. When documents and code disagree, the code is right: fix the
document.

## Commands

```sh
export CARGO_HOME=$PWD/target/cargo-home   # keeps downloads inside the project
sh scripts/check.sh                        # everything has to be green
```

- Run cargo outside the agent sandbox. The sandbox hides files called `id_*`,
  because SSH keys are, and the crate `x11rb-protocol` has an `id_allocator.rs`.
- Sound tests run only through `scripts/with-private-audio.sh`.
- Test the window with `mutter --headless --wayland`. `docs/BUILDING.md` tells
  how to draw pictures of it.
- `/tmp` can be a small memory disk. Large test data goes below `target/`.

## Never

- Change the user's music or real collection. Work on copies, with `HOME` and
  the `XDG_*` folders set to a temporary place.
- `git add -A`. Stage files by name. `.claude/` and `.mcp.json` stay out.
- Push, publish, rewrite history, or create accounts without being asked.
- Write or change a Flathub manifest, submission, or reply, or suggest text for
  one. Flathub forbids it, and disclosure does not help. Explaining and finding
  the cause of a build error is fine.
- Restart a test that failed now and then. Find the cause.

## Way of working

- One step of the roadmap at a time. Tests first, small commits, one topic each,
  in the style `feat(ui): …`.
- Read `docs/adr/0002-engine-port.md` before touching the engine.
- New text in the window needs English and German, see `docs/BUILDING.md`.
- At the end of a session, rewrite `docs/HANDOFF.md`, on a branch of its own and
  not in feature branches. It describes now, not the past.

## Delivery

Profile: **shipped software** (`delivery-workflow` skill).

- Branch from `origin/main`. Stack on another branch only when the code needs it.
- A change that users notice adds a file to `changelog.d/`, not to `CHANGELOG.md`.
- To try several open branches together, merge them into a local `preview`
  branch. Never push it or merge it anywhere.
- Never push to `main`, merge with `--admin`, or sign off for the maintainer. The
  maintainer turns on auto-merge.
