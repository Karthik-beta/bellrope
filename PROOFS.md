# Proofs

What is proven about Bellrope, what is only tested, and what has to be trusted. Everything here is about a throwaway example that Phase 1 deletes.

## Proven

[Verus](https://github.com/verus-lang/verus) proves these for every possible input. The contracts are in [`crates/core/src/lib.rs`](crates/core/src/lib.rs).

| Code | Claim | Where |
| --- | --- | --- |
| PROOF-1 | A count never passes its limit, and goes up by exactly one below it | `next_count` |
| PROOF-2 | A saved alert is never lost, whatever happens next | `decide` |
| PROOF-3 | A new alert's timer is set, ten seconds ahead, before the alert is saved, so a crash can't leave an alert without a timer | `decide` |
| PROOF-4 | A repeated timer changes nothing and saves nothing | `decide` |
| PROOF-5 | The core can't overflow, panic or read outside a list | the whole core |

## Checked in every reachable state

[Quint](https://github.com/quint-co/quint) and Apalache check the model in [`spec/alert.qnt`](spec/alert.qnt) up to ten steps, which is more than its five reachable states need. An accepted alert is never lost, it is counted once, and an alert that is waiting always has a timer. This is about the model. The code is compared with the model by replaying steps from it ([`model.rs`](crates/cloudflare/tests/model.rs)), which is a test and not a proof.

[`spec/engine.qnt`](spec/engine.qnt) models the engine that comes next. TLC visits every state of a small version, and a larger one is checked with random histories. [What it covers](docs/engine.md#what-the-model-shows) is listed with the promises. No code follows it yet.

## Only tested

| What | How |
| --- | --- |
| The adapter carries out actions in order and survives a crash after any change | [`journey.rs`](crates/cloudflare/tests/journey.rs) |
| An alert that keeps failing is tried again, and holds up no other | `journey.rs`, and `journey.test.ts` in Cloudflare's local runtime |
| Many alerts with random delays, crashes and repeats | [`simulation.rs`](crates/cloudflare/tests/simulation.rs) |
| The Worker's secret check, storage, timers and logs | [`journey.test.ts`](tests/skeleton/journey.test.ts), in Cloudflare's local runtime |
| The tests themselves notice planted bugs | [`mutants.mjs`](tools/mutants.mjs) |

## Assumed

- Cloudflare keeps what it says it has stored, and runs an alarm that is set. After an alarm fails, it tries [six more times](https://developers.cloudflare.com/durable-objects/api/alarms/) and then stops. Bellrope sets a new alarm itself, and the next request restarts one that stopped.
- Two events for the same alert don't overlap. Cloudflare can start a second request while the first waits, and nothing here tests that.
- The clock doesn't matter to correctness. A wrong clock makes a timer early or late, and nothing else.

## Trusted tools

Verus and its solver Z3, `vstd` (its library has parts that are stated and not proven), the Rust compiler, Quint, Apalache, and Cloudflare's runtime. A bug in one of these could hide a bug in Bellrope.

## Known gaps

- **Contracts can be too weak.** Verus proves what a contract says, not what was meant. Contract changes are protected and shown in the pull request.
- **The adapter isn't proven.** It is small and tested instead. The code that sets Cloudflare's single alarm is only tested in the local runtime, not by the model, the simulation or the planted bugs.
- **`--no-cheating` misses some shortcuts,** such as axioms and foreign functions. [`proofs.mjs`](tools/proofs.mjs) looks for them in the text.
- **cargo-mutants can't see inside `verus!`,** so it runs on a generated copy without the proof syntax.
- **`rustfmt` doesn't format inside `verus!`.**
