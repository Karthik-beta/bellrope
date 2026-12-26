# Status

**Now:** milestone 2, the foundation. The code is written and waits for review.

**Done:** milestone 1. A proven function ran in a deployed Cloudflare Worker within the free limits ([evidence](https://github.com/Karthik-beta/bellrope/issues/2)).

**Waiting for the maintainer**

- Merging the milestone 2 pull requests
- Applying the rules for `main` in `.github/rulesets/main.json` (REP-5)
- Turning on Discussions (COM-2)
- Deciding where Kiri keeps its storage, so the dev container can run on Windows (TOOL-3)

**Known gap:** `cargo fmt` does not format code inside `verus!` blocks. Verus has a separate formatter, `verusfmt`, which is not on the approved tool list.
