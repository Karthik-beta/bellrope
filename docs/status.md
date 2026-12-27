# Status

**Now:** every milestone of Phase 0 is built. The end-of-phase review ran on 27 December 2026. Its findings and decisions are in [the plan](prd.md#review-table).

**Next:** the maintainer closes Phase 0, and then the engine's promises are specified.

## Waiting for the maintainer

| What | Why it waits |
| --- | --- |
| Registering for the badge (BDG-1) and with Codecov (BDG-4) | The maintainer signs up personally. The answers are in [best-practices.md](best-practices.md) |
| Where Kiri keeps its storage (TOOL-3) | It lies on the C: drive now |
| Closing Phase 0 | Only the maintainer can say so |

## Not shown yet

- AGT-3: no agent session has run inside the dev container.
- AGT-13, AGT-16 and AGT-18: each needs a fresh session with a prepared case.
- AGT-17: no planted bug has been given to a separate reviewer. The end-of-phase review found real ones.
- CHK-1 and CHK-7: the quick check and CI are slower than their limits. This is the first task after Phase 0 (F-13 and F-14 in the review table).
- CHK-6: the check for missing licence headers has no broken example.
- TST-3 and CHK-3: the nightly run hasn't happened yet.
- SKL-9: the output of the rollback test wasn't kept, so only its summary shows that no alert was lost.
- CI-8: Dependabot has opened no pull request yet.

## For the next session

- The skeleton is deployed on Cloudflare, with made-up alerts only. `mise run destroy` removes it.
- CPU time on Cloudflare: the slowest of 100 requests took 4 ms, and 5 ms after a rest. While versions were being switched, two calls took 11 and 12 ms. They succeeded, but the free plan's limit is 10 ms.
- The project's settings stop an agent from merging. The maintainer merges, or tells a session to, and opens protected files for one session with `BELLROPE_UNLOCK=1`.
- The dev container needs about five minutes to build when its tools changed, and about one minute otherwise.
- `cargo fmt` doesn't format code inside `verus!` blocks. `verusfmt` would, and isn't in the approved list.
- The wait for new releases covers crates and npm packages, not the tools in `mise.toml`.
- Code navigation (AGT-14) loads from `.claude/skills/navigation` once the folder is trusted. A session started with `-p` in a folder that was never trusted has none, and says nothing about it.
