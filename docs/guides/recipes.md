# Recipes

Common jobs, step by step. Each one ends with what "done" means. For every job, `mise run check:fast` passes before you push and CI passes after.

## Fix a bug

1. Find the place: `mise run find -- "words from the report"`.
2. Write a test that fails because of the bug. Keep its output for the pull request.
3. Fix the cause once, in the code that all callers share.
4. Run `mise run check:fast`.

**Done when** the new test failed before the fix and passes after it.

## Add a feature

1. Find or open its issue, and post a plan. Wait for approval if it touches the core, a contract or a protected path.
2. Write the test or contract first.
3. Put decisions in `crates/core/`, and anything that touches the outside in `crates/cloudflare/`.
4. Run `mise run check:fast`.

**Done when** the pull request shows the feature running, not only its tests.

## Add a proof

1. Write the `ensures` line in plain words first, then in Verus.
2. Break the code on purpose. `mise run prove` must fail.
3. Repair the code, and run `mise run prove` again.
4. Add the claim to `PROOFS.md` with the next PROOF code.
5. If the number of verified items went up, raise `minimumVerified` in `budgets.json`.

**Done when** the proof fails for the broken code and passes for the right code.

## Add a Quint action

1. Add the action to `spec/alert.qnt`, and to `step` and `everyActionTest`.
2. Handle it in `crates/cloudflare/tests/model.rs`. An action that isn't handled fails the replay.
3. Run `mise run check:one -- model`, then `mise run check:one -- unit`.

**Done when** the model check passes and the replay covers the action.

## Add a dependency

1. Look for a way without it: the standard library, or a package that is already here.
2. Ask the maintainer. Say what it does, who maintains it, and what it would replace.
3. Pin the exact version, and commit the lockfile with it.

**Done when** the maintainer approved it and `mise run check:fast` passes.

## Write a decision record

1. Copy the newest file in `docs/decisions/`, and give it the next number.
2. Fill in every heading. Name at least one real alternative.
3. Set its status to Proposed. Only the maintainer accepts it.

An accepted decision is never rewritten. Write a new record, and mark the old one as replaced.

**Done when** `mise run check:one -- documents` passes.

## Run the skeleton

1. Run `mise run check:one -- journey`. It starts Cloudflare's runtime on this machine, sends a fake alert, stops the runtime and starts it again.

**Done when** three tests pass. Nothing is deployed.

## Repair CI

1. Read only the failed step. It names the rule and the fix in 40 lines or fewer.
2. Repeat it here: `mise run check:one -- unit`, with the name of the failed check.
3. Fix the code, not the check.

**Done when** the second run passes. If it fails, stop, and post what you know in the issue.
