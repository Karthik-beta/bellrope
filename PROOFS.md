# Proofs

What is proven about Bellrope, what is only tested, and what has to be trusted. PROOF-1 to PROOF-5 are about the throwaway example, which goes once the engine runs. PROOF-6 to PROOF-11 are about the engine, which runs in tests and in a test deployment.

## Proven

[Verus](https://github.com/verus-lang/verus) proves these for every possible input. The contracts are in [`lib.rs`](crates/core/src/lib.rs) for the example, and in [`engine.rs`](crates/core/src/engine.rs) for the engine.

| Code | Claim | Where |
| --- | --- | --- |
| PROOF-1 | A count never passes its limit, and goes up by exactly one below it | `next_count` |
| PROOF-2 | A saved alert is never lost, whatever happens next | `decide` |
| PROOF-3 | A new alert's timer is set, ten seconds ahead, before the alert is saved, so a crash can't leave an alert without a timer | `decide` |
| PROOF-4 | A repeated timer changes nothing and saves nothing | `decide` |
| PROOF-5 | The core can't overflow, panic or read outside a list | the whole core |
| PROOF-6 | A saved alert is never lost, and nothing changes without being saved (ENG-1) | `keeps_promises` |
| PROOF-7 | An open alert always gets the timer of its step, before it is saved. An old timer is removed only afterwards (ENG-2) | `needed`, `in_order` |
| PROOF-8 | A step ends only when its own time runs out, or when its own message is refused and the plan doesn't repeat or end there. The next one follows at once (ENG-3, ENG-6) | `decide`, `after_refusal` |
| PROOF-9 | Only an open alert contacts anyone, only for its own step, and never after an answer (ENG-4) | `contacts_rightly` |
| PROOF-10 | A step whose message wasn't taken in time is saved as missed (ENG-5) | `fired` |
| PROOF-11 | The key of an open alert changes nothing, and neither does a timer, message or button of an earlier step or round (ENG-7) | `decide` |

## Checked in every reachable state

[Quint](https://github.com/quint-co/quint) and Apalache check the model in [`spec/alert.qnt`](spec/alert.qnt) up to ten steps, which is more than its five reachable states need. An accepted alert is never lost, it is counted once, and an alert that is waiting always has a timer. This is about the model. The code is compared with the model by replaying steps from it ([`model.rs`](crates/cloudflare/tests/model.rs)), which is a test and not a proof.

[`spec/engine.qnt`](spec/engine.qnt) models the engine. TLC visits every state of a small version, and a larger one is checked with random histories. [What it covers](docs/engine.md#what-the-model-shows) is listed with the promises. [`engine.rs`](crates/cloudflare/tests/engine.rs) replays 300 random histories of it against the adapter's journey and the core, with every kind of step and crash. That is a test too.

## Only tested

| What | How |
| --- | --- |
| The adapter carries out actions in order and survives a crash after any change | [`journey.rs`](crates/cloudflare/tests/journey.rs) |
| An alert that keeps failing is tried again, and holds up no other | `journey.rs`, and `journey.test.ts` in Cloudflare's local runtime |
| An engine alert survives a crash after any change, and nobody is skipped | [`pager.rs`](crates/cloudflare/tests/pager.rs), in memory |
| An engine alert survives a forced restart, a refused message leads on at once, 100 identical requests make one alert, and the last message is sent | [`pager.test.ts`](tests/skeleton/pager.test.ts), in Cloudflare's runtime on one machine |
| An engine alert whose alarm is always lost still reaches everyone, and a damaged one stops no other | [`pager.test.ts`](tests/skeleton/pager.test.ts), with 99 lost alarms and one damaged alert |
| What an engine alert saves can be read again, and damage is noticed | [`saved.rs`](crates/cloudflare/tests/saved.rs) |
| A bad plan is refused with its lines, and an open alert goes on with its own plan (PLAN-1, PLAN-2) | [`plan_file.rs`](crates/cloudflare/tests/plan_file.rs), and `pager.test.ts` |
| A refused request saves nothing, a secret can be replaced, and one sender's limit stops no other and survives a restart (SEND-4 to SEND-6) | [`senders.rs`](crates/cloudflare/tests/senders.rs), and [`senders.test.ts`](tests/skeleton/senders.test.ts) |
| An ended alert is deleted after 30 days, and a button of a deleted alert can't answer a new one (KEEP-4) | `pager.rs`, and `pager.test.ts` |
| Only people in the plan can answer, an old button changes nothing, everyone gets the last message, and earlier messages show who answered (TEL-1 to TEL-6, PLAN-5) | [`telegram.rs`](crates/cloudflare/tests/telegram.rs), and [`answers.test.ts`](tests/skeleton/answers.test.ts) with a pretend Telegram |
| No log holds a token, a chat number, a name, a text or a code | `answers.test.ts` and `senders.test.ts`, for what happens in them |
| Many alerts with random delays, crashes and repeats | [`simulation.rs`](crates/cloudflare/tests/simulation.rs) |
| The Worker's secret check, storage, timers and logs | [`journey.test.ts`](tests/skeleton/journey.test.ts), in Cloudflare's local runtime |
| The tests themselves notice planted bugs | [`mutants.mjs`](tools/mutants.mjs) |

## Assumed

- Cloudflare keeps what it says it has stored, and runs an alarm that is set. After an alarm fails, it tries [six more times](https://developers.cloudflare.com/durable-objects/api/alarms/) and then stops. Bellrope sets a new alarm itself, and the next request restarts one that stopped.
- Two events for the same alert don't overlap. Cloudflare can start a second request while the first waits, and nothing here tests that.
- Telegram delivers a message that it says it took. Bellrope can't see whether a phone showed it.
- The clock doesn't matter to correctness. A wrong clock makes a timer early or late, and nothing else.

## Trusted tools

Verus and its solver Z3, `vstd` (its library has parts that are stated and not proven), the Rust compiler, Quint, Apalache, and Cloudflare's runtime. A bug in one of these could hide a bug in Bellrope.

## Known gaps

- **Contracts can be too weak.** Verus proves what a contract says, not what was meant. Contract changes are protected and shown in the pull request.
- **The adapter isn't proven.** It is small and tested instead. The code that sets Cloudflare's single alarm is only tested in the local runtime, not by the model, the simulation or the planted bugs.
- **`--no-cheating` misses some shortcuts,** such as axioms and foreign functions. [`proofs.mjs`](tools/proofs.mjs) looks for them in the text.
- **cargo-mutants can't see inside `verus!`,** so it runs on a generated copy without the proof syntax.
- **`rustfmt` doesn't format inside `verus!`.**
