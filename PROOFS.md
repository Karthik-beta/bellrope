# Proofs

What is proven about Bellrope, what is only tested, and what has to be trusted. It covers the core, the two models, the Cloudflare adapter, its local runtime tests and the simulator of the whole pager. The engine runs in tests and in a test deployment.

## Proven

[Verus](https://github.com/verus-lang/verus) proves these for every possible input. The contracts are in [`engine.rs`](crates/core/src/engine.rs).

| Code | Claim | Where |
| --- | --- | --- |
| PROOF-5 | The core can't overflow, panic or read outside a list | the whole core |
| PROOF-6 | A saved alert is never lost, and nothing changes without being saved (ENG-1) | `keeps_promises` |
| PROOF-7 | An open alert always gets the timer of its step, before it is saved. An old timer is removed only afterwards (ENG-2) | `needed`, `in_order` |
| PROOF-8 | A step ends only when its own time runs out, or when its own message is refused and the plan doesn't repeat or end there. The next one follows at once (ENG-3, ENG-6) | `decide`, `after_refusal` |
| PROOF-9 | Only an open alert contacts anyone, only for its own step, and never after an answer (ENG-4) | `contacts_rightly` |
| PROOF-10 | A step whose message wasn't taken in time is saved as missed (ENG-5) | `fired` |
| PROOF-11 | The key of an open alert changes nothing, and neither does a timer, message or button of an earlier step or round (ENG-7) | `decide` |

### Retired

These were about the counter of Phase 0, and went with it. Their numbers aren't used again.

| Code | Claim | What the engine has instead |
| --- | --- | --- |
| PROOF-1 | A count never passes its limit, and goes up by exactly one below it | The engine has no counter. PROOF-8 says when an alert moves to its next step |
| PROOF-2 | A saved alert is never lost, whatever happens next | PROOF-6 |
| PROOF-3 | A new alert's timer is set before the alert is saved | PROOF-7 |
| PROOF-4 | A repeated timer changes nothing and saves nothing | PROOF-11 |

## Checked in every reachable state

[Quint](https://github.com/quint-co/quint) checks the model of the engine in [`spec/engine.qnt`](spec/engine.qnt). TLC visits every state of a small version, and a larger one is checked with random histories. [What it covers](docs/engine.md#what-the-model-shows) is listed with the promises. This is about the model. [`engine.rs`](crates/cloudflare/tests/engine.rs) compares the code with it: it replays 300 random histories against the adapter's steps and the core, with every kind of step and crash. That is a test and not a proof.

[`spec/overlap.qnt`](spec/overlap.qnt) is a second model, of one alert that handles several events at once (SIM-2). [What it covers](docs/engine.md#what-the-model-of-overlapping-events-shows) is listed there too. Nothing replays it against the code. What ties them together is that each point where the code waits is marked with what can run meanwhile, and [`architecture.mjs`](tools/architecture.mjs) checks the marks.

To see whether this model finds real mistakes, `tools/model.mjs` takes away one repair at a time and expects a broken promise:

| Bug | Found? |
| --- | --- |
| [#78](https://github.com/Karthik-beta/bellrope/pull/78): two runs send at once | Yes, as a repeated message |
| #78: a message sent during an answer isn't in the history | Yes |
| #78: the check each minute deletes an earlier alarm | Yes, as an alert that waits without an alarm |
| [#73](https://github.com/Karthik-beta/bellrope/pull/73): an old last message about an open alert | Yes |
| #73: a short failure uses up the last contact, and a late message leaves no time to answer | No. Both are about how long something takes, and the model has no clock |
| [#72](https://github.com/Karthik-beta/bellrope/pull/72): a button that wakes an alert breaks it | No. It was about what an object knows of its own name after it was asleep, and no events overlapped |
| [#74](https://github.com/Karthik-beta/bellrope/pull/74): nobody is connected, and a long history is expensive to read | No. The model doesn't say who is connected or what reading costs |

`pager.rs`, `plan_file.rs`, `answers.test.ts` and `pager.test.ts` test the ones that it can't find.

## Only tested

| What | How |
| --- | --- |
| The adapter carries out actions in order, survives a crash after any change, and nobody is skipped | [`pager.rs`](crates/cloudflare/tests/pager.rs), in memory |
| An alert that keeps failing is tried again, and holds up no other | `pager.rs`, and `pager.test.ts` in Cloudflare's local runtime |
| An alert survives a forced restart, a repeated alarm does nothing twice, a refused message leads on at once, 100 identical requests make one alert, and the last message is sent | [`pager.test.ts`](tests/skeleton/pager.test.ts), in Cloudflare's runtime on one machine |
| An alert whose alarm is always lost still reaches everyone, and a damaged one stops no other (ENG-9, ENG-10) | [`pager.test.ts`](tests/skeleton/pager.test.ts), with 99 lost alarms and one damaged alert |
| What is saved can be read by the deployed versions before, and damage to an alert or a stored list is noticed (ENG-11) | [`saved.rs`](crates/cloudflare/tests/saved.rs), with fixed examples, and `rules.mjs`, which wants one for each stored name. The alert's key and text are plain strings, written and read only by the runtime tests |
| An open alert stays on the list of open alerts when calls to the list arrive in the wrong order (SIM-1). Cloudflare keeps no order [between two stubs](https://developers.cloudflare.com/durable-objects/api/stub/), and Bellrope makes one for each call | `pager.rs`, with every order of the calls of two rounds, and `pager.test.ts`, where one call is held back for three seconds |
| While the store refuses every change, a sender is told so, no message is repeated and nobody is skipped. Afterwards, open alerts [go on within minutes](docs/failures.md#how-late-alerts-are-afterwards) (KEEP-8) | `pager.rs`, with a refusal that begins after any change, and [`limits.test.ts`](tests/skeleton/limits.test.ts) with 46 alerts in Cloudflare's local runtime. A full store and a used-up plan aren't tested |
| The history holds every answer, the first refusal of each message and the time it was taken (ENG-8) | `pager.rs`, `answers.test.ts`, and the simulator, which compares the messages that were taken with the history |
| A damaged count of a sender, or a damaged note of a sent message, stops no alert (ENG-9) | [`whole_pager.rs`](crates/cloudflare/tests/whole_pager.rs) |
| A plan repeats, and an acknowledged alert comes back until it is resolved (PLAN-3, PLAN-4) | `pager.rs`, and `answers.test.ts` in Cloudflare's local runtime |
| A bad plan is refused with its lines, and an open alert goes on with its own plan (PLAN-1, PLAN-2) | [`plan_file.rs`](crates/cloudflare/tests/plan_file.rs), and `pager.test.ts` |
| A refused request saves nothing, a secret can be replaced, and one sender's limit stops no other and survives a restart (SEND-4 to SEND-6) | [`senders.rs`](crates/cloudflare/tests/senders.rs), and [`senders.test.ts`](tests/skeleton/senders.test.ts) |
| An ended alert is deleted after 30 days, and a button of a deleted alert can't answer a new one (KEEP-4) | `pager.rs`, and `pager.test.ts` |
| Only people in the plan can answer, an old button changes nothing, everyone gets the last message, and earlier messages show who answered (TEL-1 to TEL-6, PLAN-5) | [`telegram.rs`](crates/cloudflare/tests/telegram.rs), and [`answers.test.ts`](tests/skeleton/answers.test.ts) with a pretend Telegram |
| No log holds a token, a chat number, a name, a text or a code | `answers.test.ts` and `senders.test.ts`, for what happens in them |
| Many alerts with random plans, delays, refusals, answers, crashes, lost alarms and repeats | [`simulation.rs`](crates/cloudflare/tests/simulation.rs). Each has an object of its own, so each is simulated by itself |
| The whole pager with many alerts at once, when calls are late, lost or in the wrong order, objects stop, storage refuses, records of alerts and entries of the list of open alerts are damaged, and clocks jump. Once the faults stop, a message has to leave for every open accepted alert, or its status, round or step has to change, within the longest step wait of any plan in that run, plus 2 minutes, 1 more for every 40 alerts, and the time the clock went back. An acknowledged alert has the same limit with the return time in place of the step wait, if every plan returns it. Alerts with a damaged record are left out. This is looser than SIM-4, which allows 2 minutes and 1 more for every 40 late alerts (SIM-3, SIM-4) | [`whole_pager.rs`](crates/cloudflare/tests/whole_pager.rs), with the real code of the alerts, the list of open alerts, the senders' counts and the list of people, and a [pretend Cloudflare and Telegram](crates/cloudflare/tests/cloud/mod.rs). It is a simulation and not a proof |
| A pull request doesn't change who is contacted or how an alert ends without saying so (SIM-7) | [`behaviour.mjs`](tools/behaviour.mjs) compares the simulated histories of 10,000 seeds with those of the base. Half of them have no faults. It is a comparison and not a proof: what no seed reaches, or what the pretend Cloudflare doesn't imitate, stays unseen |
| The Worker's secret check, storage, timers and logs | `pager.test.ts` and `senders.test.ts`, in Cloudflare's local runtime |
| The tests themselves notice planted bugs | [`mutants.mjs`](tools/mutants.mjs) |
| The simulator of the whole pager notices planted bugs (SIM-6). One is missed on purpose: an old button that the adapter lets through, because the core refuses it too | [`planted.mjs`](tests/gates/planted.mjs), every night. Its run shows how many seeds each bug needed |
| A failure of that simulator is cut down to the fewest events, and becomes a test (SIM-5) | [`failures/`](crates/cloudflare/tests/failures), with one planted failure, three real ones and four that a rule of the simulator judged wrongly |

## Assumed

- Cloudflare keeps what it says it has stored, and runs an alarm that is set. After an alarm fails, it tries [six more times](https://developers.cloudflare.com/durable-objects/api/alarms/) and then stops. Bellrope sets a new alarm itself, and a check each minute wakes an alert whose alarm stopped.
- When storage is full or a daily limit runs out, a change or a request to an object fails with an error, and the check each minute runs again afterwards. This is taken from [Cloudflare's documentation](docs/failures.md#what-cloudflare-documents), which leaves some questions open.
- No other event runs while an alert reads or changes its storage, and others can run while it waits for anything else. Cloudflare documents this, and the second model relies on it. It doesn't document `storage.sync()`. In [its source](https://github.com/cloudflare/workerd/blob/main/src/workerd/api/actor-state.c++), other events can run during that call, and the model assumes so.
- A sender waits for the answer to a request before it sends the next one about the same key. If it doesn't, a request to resolve can arrive late and end the round that the sender has just started (FAIL-11).
- Telegram delivers a message that it says it took. Bellrope can't see whether a phone showed it.
- The clock doesn't matter to correctness. A wrong clock makes a timer early or late, and nothing else.

## Trusted tools

Verus and its solver Z3, `vstd` (its library has parts that are stated and not proven), the Rust compiler, Quint, Apalache, and Cloudflare's runtime. A bug in one of these could hide a bug in Bellrope.

## Known gaps

- **Contracts can be too weak.** Verus proves what a contract says, not what was meant. Contract changes are protected and shown in the pull request.
- **The adapter isn't proven.** It is small and tested instead. The second model isn't replayed against the code. The simulator of the whole pager runs that code, but it can only find what its pretend Cloudflare does. It imitates what `engine_object.rs`, `open_alerts.rs`, `sender_object.rs` and `telegram_object.rs` do: which step a request starts, the call that wakes each late alert, the order of the count and the alert, and the way from a button to its alert. A mistake in those files is found only in the local runtime. Checking secrets, and reading a request's text or key, isn't simulated. An older version can't be run, so a new version is only simulated as a stop with another plan.
- **A clock that goes back can lose an alert.** The number of a round, and so the version of each call to the list of open alerts, comes from the clock. If the clock goes back, a late call from before can count as newer and take an open alert off the list. If its alarm is lost as well, nothing wakes it. The simulator found this with a clock that went back by three minutes, and doesn't count it as a failure.
- **An alert that wasn't accepted can stop halfway, also without its last message (PLAN-5).** Its sender got an error or no answer, but it can have been saved and sent already (FAIL-4). If the list of open alerts never heard of it and its alarm is lost too, nothing wakes it until its key is sent again. The simulator found this, and doesn't count it as a failure.
- **An alert that ended can stay stored after its 30 days (KEEP-4),** if the alarm that deletes it fails until Cloudflare gives up on it. The check each minute doesn't look at alerts that ended. It goes when its key is used again and that alert is deleted.
- **`--no-cheating` misses some shortcuts,** such as axioms and foreign functions. [`proofs.mjs`](tools/proofs.mjs) looks for them in the text.
- **cargo-mutants can't see inside `verus!`,** so it runs on a generated copy without the proof syntax.
- **`rustfmt` doesn't format inside `verus!`.**
