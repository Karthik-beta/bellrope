# ADR-0005: A public evidence page

**Status:** Proposed
**Date:** 28 December 2026
**Governs:** `PROOFS.md`, `tools/wiki.mjs`, `.github/workflows/wiki.yml`

## Context

The [plan](../prd.md) wants evidence that anyone can rerun. [`PROOFS.md`](../../PROOFS.md) says what is proven, modelled, tested and assumed. It doesn't show the last run's numbers. CI's report lists failures only, and the counts stay in job logs. **No delivery time has been measured:** nobody in the [1,000 alert run](../engine.md#what-1000-alerts-cost) was connected. A page can't show one until something measures it.

## Options

1. **Keep `PROOFS.md` as it is.** No new code. A claim goes stale when someone changes the code and forgets the text, and readers get no run to look at. A contributor repeats it with `mise run check`, `mise run check:deep` (planted bugs and 100,000 simulated histories) or `mise run check:one -- model`.
2. **A page that CI writes from its reports,** into the wiki, so no outside service. Each number has its commit, date, run and command. It costs a script, its test, and repairs when a tool changes its output. `wiki.mjs` removes every page before it writes, so the same job must write this one. After a failed or missing run the page must say so, or old numbers look current.
3. **A page written by hand.** Easy to explain, and no code. Every number is stale after the next merge, and one maintainer has to copy each of them again.

## Decision

Proposed, not decided: option 2 when the public launch is prepared, and option 1 until then. The page holds numbers only and links to `PROOFS.md` for the claims:

| Row | Command | What the page must say beside it |
| --- | --- | --- |
| Proofs | `mise run check:one -- proof` | It covers the core only, and only what each contract says |
| Models | `mise run check:one -- model` | It is about the model, not the code |
| Simulated histories | `mise run simulate` | A simulation is a test, not a proof. This command runs one alert at a time. The simulator of the whole pager, with many alerts, runs with the unit tests |
| Planted bugs | `mise run check:one -- mutants`, and `model` | Which were missed. "All caught" is about the bugs that were planted, not all bugs |
| Delivery times | none yet | Not measured |

## Reason

Copied numbers are the part that goes stale, so a machine should copy them. Claims and their limits change rarely and need judgement, so they stay written.

**Against it:** it is new code for one maintainer, for readers who don't exist yet. A green table looks like more than it is, and can be read without the limits beside it. `PROOFS.md` with links to CI's runs may be enough. The known missed bugs are [written by hand](../../PROOFS.md#checked-in-every-reachable-state), and would stay so.

## Consequences

- Nothing is built by this record.
- Delivery times need a definition, a measurement with a connected person or a pretend Telegram, and their own change. A time until Telegram takes a message isn't a time until a phone shows it.
- A cost measurement needs a deployed Worker and a Cloudflare token, so not everyone can repeat it.
