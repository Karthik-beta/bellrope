# The first version

**Status:** Approved by the maintainer on 27 December 2026, with every recommended choice. TEL-7, KEEP-7 to KEEP-9 and SIM-1 to SIM-7 were approved on 28 December 2026.

One person installs Bellrope in their own Cloudflare account, connects a Telegram bot, and writes one plan. An agent sends an alert, and Telegram messages go out until someone presses a button. The promises are in [engine.md](engine.md), and this page says what has to be built to keep them.

## Sending an alert

| Code | Requirement | Pass check |
| --- | --- | --- |
| SEND-1 | One request with a key and a short text starts an alert. The answer "accepted" comes only after it is saved and its timer is set | Stops at every point between the request and the answer |
| SEND-2 | A second request with the key of an open alert returns that alert and contacts nobody new | A test that sends the same key 100 times at once |
| SEND-3 | The sender can resolve an alert and read its state, with the history that ENG-8 describes | A test through the real endpoints |
| SEND-4 | Each sender has its own secret, which can be replaced without stopping the others | A test with two senders, where one secret is replaced |
| SEND-5 | A wrong secret, a missing field or a text that is too long is refused with a reason, and saves nothing | One test for each |
| SEND-6 | One sender can't use up the free plan alone: requests above a set limit are refused, and the refusal says when to try again | A test that goes over the limit |

## The plan

| Code | Requirement | Pass check |
| --- | --- | --- |
| PLAN-1 | A plan is a file with ordered steps: who, and how long to wait. It is checked before it is used, and a bad one is refused with the line that is wrong | A broken example for each rule |
| PLAN-2 | An open alert keeps the plan it started with | A test that changes the plan while an alert is open |
| PLAN-3 | The plan repeats up to three times. Then the alert is unanswered, and the sender can see it | The model, and a test |
| PLAN-4 | An acknowledged alert comes back only if the plan sets a time for it | The model, and a test |
| PLAN-5 | When an alert ends unanswered, everyone in the plan gets one last message. It is tried every five minutes for an hour, until Telegram takes it | A pretend Telegram, with a stop before the last message, and one that refuses it |

## Telegram

| Code | Requirement | Pass check |
| --- | --- | --- |
| TEL-1 | The message shows the text, and buttons to acknowledge or resolve | A real message on the maintainer's phone |
| TEL-2 | A button names its alert, round and step. One from an earlier round changes nothing and says so | A test that presses an old button |
| TEL-3 | Only people in the plan can answer, and only requests that carry the secret agreed with Telegram are read | A test with a stranger, and one with a wrong secret |
| TEL-4 | A refusal moves to the next step at once, but the plan waits before it repeats or ends, and tries the refused message again during that wait (ENG-6). No answer from Telegram within ten seconds counts as a refusal | A pretend Telegram that refuses, and one that never answers |
| TEL-5 | After someone answers, the earlier messages show who did | A real alert with two people |
| TEL-6 | A person connects by sending the bot a code, and gets a test message. Nobody can be in a plan before that | A test, and one real connection |
| TEL-7 | The owner can remove a person, and list who is connected. Only names are shown, never chat numbers. A removed person counts as one who can't be reached, so the next one is contacted at once, and their old buttons change nothing | Tests, also with an open alert that has the removed person in its plan |

## Keeping the promises

| Code | Requirement | Pass check |
| --- | --- | --- |
| KEEP-1 | The code follows the model: histories from `spec/engine.qnt` are replayed against it | Every kind of step is replayed |
| KEEP-2 | A list of open alerts is saved before "accepted" is answered. Every minute, a scheduled run looks for alerts that are overdue and wakes them | A test on Cloudflare with a timer that was removed |
| KEEP-3 | An alert that can't be read is reported, and the others go on | A test with one broken record among a hundred |
| KEEP-4 | Finished alerts are deleted after 30 days | A test with a changed clock |
| KEEP-5 | Each request stays under the free plan's 10 ms of CPU time, for 99 of 100 | 1,000 made-up alerts on Cloudflare |
| KEEP-6 | An agent can install it from the documents alone, in 15 minutes | A fresh session with an empty account |
| KEEP-7 | An optional heartbeat, off by default: after each check that could read and write its storage, Bellrope calls one address. A service outside Bellrope then notices when the calls stop. A slow or failing service never delays an alert | A test in the local runtime with a pretend service, and one that can't use its storage |
| KEEP-8 | When storage is full or the free plan's daily limit runs out, a new alert is refused with a reason, and open alerts go on once storage works again | Tests with a store that refuses to save and with a used-up limit, which also measure how late the alerts are |
| KEEP-9 | Every kind of saved data can be read by the version before and the version after it (ENG-11) | Fixed examples from each deployed version, read in both directions |

## Showing that the promises hold together

The core is proven. These requirements cover the whole pager, when events overlap, arrive in the wrong order or fail together. A simulation isn't a proof, and no document calls it one.

| Code | Requirement | Pass check |
| --- | --- | --- |
| SIM-1 | Calls between the pager's parts that arrive late or in the wrong order never drop an open alert from the list of open alerts | A test that delivers them in the wrong order |
| SIM-2 | A model covers events that overlap in one alert, such as an answer during a send. Every point where the code waits is marked with what can run meanwhile | The model finds the bugs of #72, #73, #74 and #78 when each repair is undone. Where it can't, `PROOFS.md` says so. A new point without a mark fails a check |
| SIM-3 | A simulator runs the whole pager with many alerts and faults, and one seed decides everything. Nothing accepted is lost, invented or sent to the wrong person | A fixed set of seeds in under 60 seconds in CI, and up to 60 minutes each night |
| SIM-4 | Once the faults stop, every open alert moves on or ends within two minutes, and one more minute for every 40 alerts that are late | The simulator checks it for each seed |
| SIM-5 | One command replays a failure. It is cut down to the fewest events, and becomes a permanent test | A planted failure |
| SIM-6 | The simulator is tested with at least 10 planted bugs | A list of which it caught, which it missed, and how many seeds each needed |
| SIM-7 | A pull request that changes who is contacted or how an alert ends fails, unless it says that this is intended and names the requirement | 10,000 seeds on main and on the pull request. Versions that can't run the same seeds are "not comparable", never "no change" |

## Choices made

| Question | Chosen | Why |
| --- | --- | --- |
| Where does the plan live? | In a file that is deployed with the Worker | It is reviewed and kept in Git like code. A page to edit it can come later |
| What if an alert is unanswered? | The sender sees it, and everyone in the plan gets one last message | An agent that doesn't look again would never know |
| How is the example removed? | In one pull request, once the new core passes the same checks | The checks are never without something to check |

The people in a plan and the texts of alerts are private. They stay out of the repository, the logs and the tests.
