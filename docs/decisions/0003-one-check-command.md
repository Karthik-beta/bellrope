# ADR-0003: One check command and pinned tools

**Status:** Accepted
**Date:** 26 December 2026
**Governs:** TOOL-1 to TOOL-5, CHK-1 to CHK-7, CI-1 to CI-3, `mise.toml`, `tools/check.mjs`

## Context

People and agents need the same answer to "is this right?", on any machine. Many of the tools are only weeks old.

## Options

1. **mise with a lockfile, and one short script** that lists every check.
2. **Nix.** Stricter, but hard to learn and awkward on Windows.
3. **A separate CI workflow for each tool.** Common, but nobody can run the same thing at home.

## Decision

Option 1. `mise run check` is the full check, and CI runs the same command inside the dev container.

## Reason

One list can be tested: each check has a broken example that it must reject. Checksums stop a changed download.

## Consequences

- Versions are exact, and an update is a normal pull request.
- Quint and worker-build download helpers of their own. They get checked copies instead.
- The scripts run on Node.js, which Wrangler needs anyway.
