# Status

**Now:** the maintainer closed Phase 0 on 27 December 2026, and accepted the exceptions below. The review's findings are in [the plan](prd.md#review-table).

**Plan:** [Phase 1](prd.md#phase-1-plan) has ten milestones, 8 to 17. Milestone 8 is done.

**Next:** [what the engine promises](engine.md) is approved, and its model is checked. [The first version's requirements](first-version.md) are approved too. [The core](../crates/core/src/engine.rs) is proven and follows the model. It runs in Cloudflare's local runtime with a pretend channel, and a check each minute wakes alerts that are late. Deleting finished alerts, and reading data from older versions, come next (milestone 11).

## Waiting for the maintainer

| What | Why it waits |
| --- | --- |
| Registering for the badge (BDG-1) and with Codecov (BDG-4) | The maintainer signs up personally. The answers are in [best-practices.md](best-practices.md) |
| Where Kiri keeps its storage (TOOL-3) | It lies on the C: drive now |

## Accepted exceptions

These weren't met or shown when Phase 0 closed. They stay open as work.

- AGT-3: no agent session has run inside the dev container.
- AGT-13, AGT-16 and AGT-18: each needs a fresh session with a prepared case.
- SKL-5: not met. On 27 December 2026 the slowest of 100 calls used 12.0 ms of CPU time, and the limit is 10 (F-19). No call failed.
- CHK-1: the quick check for a change to the core took about 56 seconds, and the limit is 30. It does less since #46, and hasn't been measured again.
- CHK-7: a change to documents now needs less than a minute of work in CI, plus the wait for a machine. A failing unit test took about 7 minutes to show, and the limit is 5. Most of that was building the container and waiting for a machine.
- CHK-6: the check for missing licence headers has no broken example.
- TST-3 and CHK-3: the deep check passed when it was started by hand. Its first run at night hasn't happened yet.
- SKL-9: the output of the rollback test wasn't kept, so only its summary shows that no alert was lost.
- CI-8: Dependabot has opened no pull request yet.

## For the next session

- The skeleton is deployed on Cloudflare, with made-up alerts only. `mise run destroy` removes it.
- CPU time on Cloudflare: read `workersInvocationsAdaptive` in its analytics. It needs no test deployment, unlike the stored logs.
- The project's settings stop an agent from merging. The maintainer merges, or tells a session to, and opens protected files for one session with `BELLROPE_UNLOCK=1`.
- The dev container needs about five minutes to build when its tools changed, and about one minute otherwise.
- `cargo fmt` doesn't format code inside `verus!` blocks. `verusfmt` would, and isn't in the approved list.
- The wait for new releases covers crates and npm packages, not the tools in `mise.toml`.
- Code navigation (AGT-14) loads from `.claude/skills/navigation` once the folder is trusted. A session started with `-p` in a folder that was never trusted has none, and says nothing about it.
