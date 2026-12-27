# Status

**Now:** milestones 1 to 6 are built, except for the parts below that wait for the maintainer.

**Next:** the exit check and the end-of-phase review (milestone 7).

## Waiting for the maintainer

| What | Why it waits |
| --- | --- |
| Deploying the skeleton | Every deployment needs approval. SKL-5, SKL-7 and SKL-9 can only be shown on Cloudflare |
| Fresh agent sessions for AGT-8, AGT-9, AGT-17 and DOC-10 | Each run costs money. For AGT-9: `mise run trial -- COMMAND` |
| Accepting ADR-0001 to ADR-0004 | They are proposals until then |
| Turning on Discussions (COM-2) | A repository setting |
| Registering for the badge (BDG-1) and with Codecov (BDG-4) | The maintainer signs up personally. The answers are in [best-practices.md](best-practices.md) |
| Where Kiri keeps its storage (TOOL-3) | It lies on the C: drive now |

## For the next session

- An agent can't merge here (AGT-4). The maintainer merges, and opens protected files for one session with `BELLROPE_UNLOCK=1`.
- The dev container needs about five minutes to build when its tools changed, and about one minute otherwise.
- `cargo fmt` doesn't format code inside `verus!` blocks. `verusfmt` would, and isn't in the approved list.
- The wait for new releases covers crates and npm packages, not the tools in `mise.toml`.
- Code navigation (AGT-14) loads from `.claude/skills/navigation` once the folder is trusted. A session started with `-p` in a folder that was never trusted has none, and says nothing about it.
