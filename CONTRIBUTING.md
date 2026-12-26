# Contributing

Bellrope is in Phase 0 and has no usable product yet. Reports, corrections and questions are welcome.

## Before you start

1. Open an issue, or comment on an existing one. Typos and other tiny fixes need only a pull request.
2. Wait for the maintainer to agree on the approach if the change touches the architecture, a proof, a check or `docs/prd.md`.

## Set up

You need Linux, or a container tool that can open the folder `.devcontainer/`. Install [mise](https://mise.jdx.dev) and Git, then run:

```sh
mise run setup
mise run check:fast
```

`check:fast` covers what you changed. CI runs the full check on your pull request, and only that result counts.

## Commit messages

Use `type: what changed`, for example `fix: count a repeated timer once`. The types are `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `build`, `ci`, `chore`, `proof` and `revert`.

Lines that credit an AI tool as an author are rejected. The person who submits a change is responsible for it.

## Sign your work

Each commit needs a line such as `Signed-off-by: Your Name <you@example.com>`. With it you confirm the [Developer Certificate of Origin](https://developercertificate.org): you wrote the change, or have the right to submit it. After `mise run setup`, a Git hook adds the line from your own Git settings. Without the hook, use `git commit --signoff`.

## Pull requests

- Keep to one concern, and link the issue.
- Give the evidence: the command and its result.
- List any protected path and proof contract you change. `node tools/honesty.mjs list` prints them.
- To remove or skip a test, add a line to the commit message: `Removed-test: NAME, #ISSUE reason`.

By contributing, you agree that your work is licensed under both the MIT and Apache 2.0 licences.
