# Contributing

Thank you for helping. Rellura is maintained by one person in their spare time,
so an answer can take a week. The [code of conduct](CODE_OF_CONDUCT.md) applies
to everyone, and names the address for complaints.

## Report a problem or an idea

[Open an issue](https://github.com/Rellura/rellura/issues/new/choose). The form
asks for what is needed. Please do not attach music you may not share.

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
5. If users will notice the change, add a file to
   [changelog.d](changelog.d/README.md).

Keep a pull request to one topic. Commit messages look like
`fix(ui): keep the selection after a search`.

Test with copies of your music. Rellura must never write to music files.

If a test fails now and then, do not just run it again. Report it, or look for
the cause.

### From fork to pull request

Fork the repository on GitHub, then:

```sh
git clone https://github.com/YOUR-NAME/rellura.git
cd rellura
git remote add upstream https://github.com/Rellura/rellura.git
git switch -c fix-selection

# Change the code, then look at what you changed.
git diff
sh scripts/check.sh

git add crates/ui/src/gui.rs
git commit -s -m "fix(ui): keep the selection after a search"
git push -u origin fix-selection
```

The `-s` signs the commit off. Please read
[License and sign-off](#license-and-sign-off) before you use it, because you
confirm something with it. Git prints a link that opens the pull request.

Two checks must pass before a change can be merged: `check` runs
`scripts/check.sh`, and `signoff` looks for the sign-off. For your first pull
request the maintainer has to start them. All your commits are merged as one.

## Using AI

AI tools are welcome, and much of Rellura was written with one. The rules:

- You have read and understood every line, and can explain it in the review.
- You ran the checks yourself.
- Commits made with AI carry a `Co-Authored-By` line that names the tool.
- Write issues and answers in the review yourself. Translation tools are fine.

## Rellura may be sold

**Please read this before you contribute.** Rellura is a project of DB-RAG UG
(haftungsbeschränkt). The company may sell ready-made packages, above all for
Windows, macOS, and Android, in app stores and elsewhere. Your contribution can
be part of a paid package, and you are not paid for it.

- The source code stays public under the GPL. Anyone may build, change, and
  share it for free.
- The plan is to offer the packages for free on GitHub. The stores are for
  people who want an easy installation and updates. There may be a free version
  in the stores too.

## License and sign-off

Your contribution is licensed under [GPL-3.0-or-later](COPYING), like the rest,
with one additional permission under section 7 of the GPL:

> Everyone may distribute this contribution, alone or as part of Rellura,
> through app stores, free of charge or for a price, even if the terms of the
> store add restrictions that the GPL does not allow. The condition is that the
> complete source code of the distributed version is publicly available under
> the GPL.

Some stores set such terms, and without this permission the GPL could keep
Rellura out of them. It is given to everyone, not only to the company.

You keep your copyright, and there is no separate agreement to sign.

### What the sign-off means

Every commit needs a line like this at the end of its message:

```
Signed-off-by: Your Name <you@example.com>
```

With it you confirm two things:

- the [Developer Certificate of Origin](https://developercertificate.org): you
  wrote the change, or have the right to pass it on under this license;
- you give the additional permission above, and know that Rellura may be sold.

Why this is needed: you keep the copyright on your change, so Rellura may only
use it because you allow it. The line records that permission next to the change,
and there is no contract to sign. The Linux kernel and many other projects do
the same. Only you can confirm this, so nobody else, and no AI tool, should add
the line for you.

If you add code by someone else, name its source and license in the pull
request. That person has not given the additional permission.

### How to sign off

Tell Git once who you are. Both become public with your commits. If you do not
want to show your address, use the noreply address from your
[GitHub e-mail settings](https://github.com/settings/emails).

```sh
git config user.name "Your Name"
git config user.email "you@example.com"
```

From then on, `git commit -s` adds the line. The small `-s` is the sign-off. The
capital `-S` is something else, a cryptographic signature, and is not needed.

If the `signoff` check is red, nothing is lost. You can add the line later.

Only the last commit is missing it:

```sh
git commit --amend --no-edit -s
git push --force-with-lease
```

Several commits on your branch are missing it, and all of them are yours:

```sh
git fetch upstream
git rebase --signoff upstream/main
git push --force-with-lease
```

The line is there, but the check is still red: its address has to be the same as
the author's address of the commit. Compare them with `git log -1 --format=full`.
If the author is wrong, set `user.email` as above, then:

```sh
git commit --amend --no-edit --reset-author -s
git push --force-with-lease
```

In the editor on the GitHub website, type the line yourself, at the end of the
description of the commit.
