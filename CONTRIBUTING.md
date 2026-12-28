# Contributing

Thank you for looking. Bellrope has no usable product yet, so questions, corrections and ideas help as much as code.

## A small fix

For a typo, a broken link or an unclear sentence, open the file on GitHub, press the pencil and propose your change. You need no issue and no tools. CI checks it for you.

## A question or a problem

Open an issue in your own words. The form is a help and not a duty, and the maintainer sets the labels.

## A code change

1. **Say what you plan** in an issue, or comment on an existing one. Wait for an answer only if the change touches the architecture, a proof or `docs/prd.md`, so that your work isn't wasted.
2. **Set up.** You need Linux, or a container tool that can open the folder `.devcontainer/`. Install [mise](https://mise.jdx.dev) and Git, then run:

   ```sh
   mise run setup
   mise run check:fast
   ```

   `check:fast` covers what you changed. If the setup gives you trouble, skip it: CI runs the full check on your pull request.
3. **Open a pull request.** Say what you changed and why. A draft is welcome if you want early comments.

If a check fails, the job `passed` says what broke and how to fix it. If that doesn't help, ask in the pull request.

## What is required

- **Your sign-off.** Each commit needs a line such as `Signed-off-by: Your Name <you@example.com>`. With it you confirm the [Developer Certificate of Origin](https://developercertificate.org): you wrote the change, or have the right to submit it. `git commit --signoff` adds it, and so does a Git hook after `mise run setup`.
- **Working tests.** To remove or skip one, add a line to the commit message: `Removed-test: NAME, #ISSUE reason`.
- **No AI tool as an author.** Lines that credit one are rejected, because the person who submits a change is responsible for it.

By contributing, you agree that your work is licensed under both the MIT and Apache 2.0 licences.

## Commit messages

The form is `type: what changed`, for example `fix: count a repeated timer once`. The types are `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `build`, `ci`, `chore`, `proof` and `revert`. If yours look different, CI only gives a hint.

## Pull requests

The maintainer's own pull requests follow stricter rules, which CI enforces for them alone:

- Keep to one concern, and link the issue.
- Give the evidence: the command and its result.
- List any protected path and proof contract that changes. `node tools/honesty.mjs list` prints them.
