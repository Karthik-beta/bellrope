# Status

**Now:** the maintainer closed Phase 0 on 27 December 2026, and accepted the exceptions below. The review's findings are in [the plan](prd.md#review-table).

**Plan:** [Phase 1](prd.md#phase-1-plan) has ten milestones, 8 to 17. Milestones 8 to 13 are done. Milestone 14, which removes the Phase 0 example, is built and not deployed yet. Milestone 15 is built, and one person has answered alerts on a phone. A second person hasn't tried it yet.

**What works:** a sender with its own secret starts [an alert](engine.md) with a text. The people in [the plan](guides/plan.md) are contacted one after another through Telegram, and answer with a button. If nobody answers, everyone gets a last message. A check each minute wakes alerts that are late, and an alert is deleted 30 days after it ended. All of this is deployed for tests. There, [1,000 made-up alerts](engine.md#what-1000-alerts-cost) ended as they should, within the free plan's limits (KEEP-5).

**Next:** deploy the Worker without the Phase 0 example, alone and before any other change (milestone 14). After that come the test with two people (milestone 15) and the install guide (milestone 16).

## Waiting for the maintainer

| What | Why it waits |
| --- | --- |
| A second person with a phone, for ten minutes | Milestone 15 needs two people who answer the same alert |
| An empty Cloudflare account | Milestone 16 tests the install guide in it (KEEP-6) |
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

- The engine and the Phase 0 example are deployed on Cloudflare, with made-up alerts only. The next deployment deletes the example's stored alerts for good, and `mise run rollback` can't go back past it (FAIL-7). Afterwards, remove `ALERT_SECRET` from Cloudflare and from the secrets file. `mise run destroy` removes everything.
- CPU time on Cloudflare: read `workersInvocationsAdaptive` in its analytics. It needs no test deployment, unlike the stored logs.
- The project's settings stop an agent from merging. The maintainer merges, or tells a session to, and opens protected files for one session with `BELLROPE_UNLOCK=1`.
- The dev container needs about five minutes to build when its tools changed, and about one minute otherwise.
- `cargo fmt` doesn't format code inside `verus!` blocks. `verusfmt` would, and isn't in the approved list.
- The wait for new releases covers crates and npm packages, not the tools in `mise.toml`.
- Code navigation (AGT-14) loads from `.claude/skills/navigation` once the folder is trusted. A session started with `-p` in a folder that was never trusted has none, and says nothing about it.
