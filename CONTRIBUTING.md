# Contributing

Thank you for helping. Rellura is maintained by one person in their spare time,
so an answer can take a week.

## Report a problem

Open an issue with your version (`rellura --version`), your distribution, what
you did, what happened, and what you expected. For trouble with sound, name the
output device and the file format. Please do not attach music you may not share.

Security problems are reported privately, see [SECURITY.md](SECURITY.md).

## Before you write code

- Small fixes: send a pull request right away.
- Anything larger: open an issue first. The [roadmap](ROADMAP.md) and the
  [scope](docs/adr/0006-scope.md) say what fits. This saves you from work that
  is not merged.

## Make a change

1. Set up the build with [docs/BUILDING.md](docs/BUILDING.md).
   [ARCHITECTURE.md](ARCHITECTURE.md) explains the parts.
2. Write a test that fails without your change, where that is possible.
3. Run `sh scripts/check.sh`. It has to be green. If you touched the engine or
   the audio outputs, also run `sh scripts/test-output-loss.sh`.
4. New text in the window needs English and German. If you do not speak German,
   say so in the pull request.
5. Add a line to [CHANGELOG.md](CHANGELOG.md) if users will notice the change.

Keep a pull request to one topic. Commit messages look like
`fix(ui): keep the selection after a search`.

Test with copies of your music. Rellura must never write to music files.

If a test fails now and then, do not just run it again. Report it, or look for
the cause.

## Using AI

AI tools are welcome, and much of Rellura was written with one. The rules:

- You have read and understood every line, and can explain it in the review.
- You ran the checks yourself.
- Commits made with AI carry a `Co-Authored-By` line that names the tool.
- Write issues and answers in the review yourself. Translation tools are fine.

## License and sign-off

Your contribution is licensed under [GPL-3.0-or-later](COPYING), like the rest.
You keep your copyright, and there is no contributor agreement to sign.

Every commit needs a `Signed-off-by` line, which `git commit -s` adds. With it
you confirm the [Developer Certificate of Origin](https://developercertificate.org):
you wrote the change, or have the right to pass it on under this license.
The name and e-mail address in it become public. GitHub's noreply address is
fine.
