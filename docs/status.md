# Status

**Now:** the maintainer closed Phase 0 on 27 December 2026, and accepted the exceptions below. The review's findings are in [the plan](prd.md#review-table).

**Plan:** [Phase 1](prd.md#phase-1-plan) has eleven milestones, 8 to 18. Milestones 8 to 14 are done. Milestone 18 is built, and comes before the exit check in 17. Its nightly jobs ran for the first time on 28 December 2026. They caught 20 of 21 planted bugs, and the one that is missed on purpose stayed missed. The hour of new seeds failed four of them ([#112](https://github.com/Karthik-beta/bellrope/issues/112)). In all four a rule of the simulator was wrong, and not the pager. Milestone 15 is built, and one person has answered alerts on a phone. A second person hasn't tried it yet. A first review of the evidence for Phase 1 is done, and [what it found](#what-the-review-of-phase-1-found) is below.

**What works:** a sender with its own secret starts [an alert](engine.md) with a text. The people in [the plan](guides/plan.md) are contacted one after another through Telegram, and answer with a button. If nobody answers, everyone gets a last message. A check each minute wakes alerts that are late, and an alert is deleted 30 days after it ended. The owner can list who is connected and remove a person (TEL-7). All of this is deployed for tests. There, [1,000 made-up alerts](engine.md#what-1000-alerts-cost) ended as they should, within the free plan's limits (KEEP-5). [#103](https://github.com/Karthik-beta/bellrope/pull/103), [#105](https://github.com/Karthik-beta/bellrope/pull/105), [#106](https://github.com/Karthik-beta/bellrope/pull/106) and [#109](https://github.com/Karthik-beta/bellrope/pull/109) were deployed on 28 December 2026, and [#110](https://github.com/Karthik-beta/bellrope/pull/110) on 29 December. After each, a test alert was opened, taken by Telegram and resolved.

**A timer that is lost (KEEP-2)** was tried on Cloudflare on 29 December 2026, with a temporary copy of the Worker, a pretend Telegram and two alerts that never got an alarm. The check each minute woke both at every step, and both ended as unanswered. The second alert had its first message after 101 seconds, and each step of one minute took about three. The first alert was sent minutes after the copy was deployed and waited ten minutes, probably because [a new Worker's check starts late](guides/install.md#7-deploy-a-person).

A pull request that changes who is contacted or how an alert ends [fails unless it says so](guides/recipes.md#change-behaviour-on-purpose) (SIM-7). This compares simulated histories, and proves nothing.

**Next:** test with two people (milestone 15), which waits for the maintainer. Then the maintainer decides whether Phase 1 closes. [The demo](guides/demo.md) is built.

## Waiting for the maintainer

| What | Why it waits |
| --- | --- |
| A second person with a phone, for ten minutes | Milestone 15 needs two people who answer the same alert |
| An empty Cloudflare account | The install test (KEEP-6) needs it. It was [moved to later](#moved-to-later) |
| Registering for the badge (BDG-1) and with Codecov (BDG-4) | The maintainer signs up personally. The answers are in [best-practices.md](best-practices.md) |
| Where Kiri keeps its storage (TOOL-3) | It lies on the C: drive now |

## What the review of Phase 1 found

On 28 December 2026, every requirement and promise was compared with its test, proof or measurement. These problems were found, by the review or by the tests and models that followed it, and fixed the same day:

| Problem | Fixed in |
| --- | --- |
| A button that woke an alert after a few quiet minutes broke it | [#72](https://github.com/Karthik-beta/bellrope/pull/72). On the deployed pager, a test alert was then acknowledged on a phone, left alone for almost nine minutes, and resolved |
| One short failure at Telegram could use up a plan's last contact, a late message left no time to answer, and an old last message could be sent about an open alert | [#73](https://github.com/Karthik-beta/bellrope/pull/73) |
| An alert was accepted although nobody in its plan was connected, and a key that is reused all day got more expensive to read | [#74](https://github.com/Karthik-beta/bellrope/pull/74) |
| Two runs could send the same message when Telegram answered slowly, a message sent during an answer was missing from the history, and the check each minute could delete an earlier alarm | [#78](https://github.com/Karthik-beta/bellrope/pull/78) |
| A late call to the list of open alerts could take an open alert off it, or delay it | [#96](https://github.com/Karthik-beta/bellrope/pull/96) |
| A message could go out after someone had answered, or about an earlier round after the same key had started again | [#103](https://github.com/Karthik-beta/bellrope/pull/103) |
| While storage refused every change, a message that Telegram had taken could go out again at every try, and a sender could get an error without a reason | [#105](https://github.com/Karthik-beta/bellrope/pull/105) |
| An earlier message could take over the text of a new alert with the same key | [#106](https://github.com/Karthik-beta/bellrope/pull/106) |
| With a damaged list of people, alerts were accepted although nobody could be contacted, and the owner couldn't repair it | [#109](https://github.com/Karthik-beta/bellrope/pull/109) |
| People who are only in a new plan got no message if an alert started again during a run, an open alert could leave the list of open alerts when its entry was damaged, and an alert could be accepted before the list knew its round | [#110](https://github.com/Karthik-beta/bellrope/pull/110) |
| A damaged alert was tried again every 30 seconds for ever, and stored a row each time | [#111](https://github.com/Karthik-beta/bellrope/pull/111) |

Still open:

- **A full store and a used-up free plan (KEEP-8) are only tested with a store that is told to refuse.** What Cloudflare does then is [taken from its documentation](failures.md#when-storage-is-full-or-a-daily-limit-runs-out).
- **The heartbeat (KEEP-7) has only been tested with a pretend service.** It is optional, and the sender still has to check until someone answers. [The list of failures](failures.md) says what stays unseen.
- **Partly shown:** ENG-11 has fixed examples of every saved value but the alert's key and text, which are plain strings that the runtime tests write and read. After going back to a version from before the list of open alerts had versions, the list reads a newer entry as late, so its alert is woken early.

## Accepted limits of Phase 1

Accepted by Karthik on 28 December 2026. Nothing is built for them now.

- SEND-3 and ENG-8: the history doesn't hold every try. ENG-8 now says what it does hold.
- SEND-6 and FAIL-10: a flood of requests can use up the free plan, and then alerts stop until midnight UTC. The install guide advises the paid plan, as [ADR-0006](decisions/0006-a-flood-of-requests.md) decides.
- FAIL-12: all alerts need the one list of people, so a damaged list affects all of them.
- ENG-5 and KEEP-8: during an outage, a message can occasionally arrive twice.
- KEEP-2: an open alert can be forgotten if the clock goes back and its alarm is lost too.
- FAIL-11: a late request to resolve can end a newer round of the same key.
- KEEP-4: an alert that ended, or whose sender never got an answer, can stay stored for longer than 30 days if Cloudflare gives up on its alarm.
- PLAN-5 and FAIL-4: an alert that wasn't accepted can stop halfway, without its last message, if the list of open alerts never heard of it and its alarm is lost too. Accepted on 29 December 2026.
- SIM-4: the simulator allows more time than the requirement says, because an open alert may be waiting for a person.
- KEEP-9 and ENG-11: going back to an older version is checked with saved examples, not by running that version.

## Moved to later

- KEEP-6: nobody has installed Bellrope from the documents alone, in an empty account. Karthik moved this test to later on 29 December 2026, so it doesn't stop Phase 1 from closing. It must pass before anyone else is told to install Bellrope.

## Accepted exceptions

These weren't met or shown when Phase 0 closed. They stay open as work.

- AGT-3: no agent session has run inside the dev container.
- AGT-13, AGT-16 and AGT-18: each needs a fresh session with a prepared case.
- SKL-5: not met. On 27 December 2026 the slowest of 100 calls used 12.0 ms of CPU time, and the limit is 10 (F-19). No call failed.
- CHK-1: the quick check for a change to the core took about 56 seconds, and the limit is 30. It does less since #46, and hasn't been measured again.
- CHK-7: a change to documents now needs less than a minute of work in CI, plus the wait for a machine. A failing unit test took about 7 minutes to show, and the limit is 5. Most of that was building the container and waiting for a machine.
- CHK-6: the check for missing licence headers has no broken example.
- SKL-9: the output of the rollback test wasn't kept, so only its summary shows that no alert was lost.
- CI-8: Dependabot has opened no pull request yet.

## For the next session

- The engine is deployed on Cloudflare, with made-up alerts only. `mise run rollback` can't go back to a version that still had the Phase 0 example (FAIL-7). The example's secret, `ALERT_SECRET`, isn't used any more and can be removed. `mise run destroy` removes everything.
- CPU time on Cloudflare: read `workersInvocationsAdaptive` in its analytics. It needs no test deployment, unlike the stored logs.
- The project's settings stop an agent from merging. The maintainer merges, or tells a session to, and opens protected files for one session with `BELLROPE_UNLOCK=1`.
- The dev container needs about five minutes to build when its tools changed, and about one minute otherwise.
- `cargo fmt` doesn't format code inside `verus!` blocks. `verusfmt` would, and isn't in the approved list.
- The wait for new releases covers crates and npm packages, not the tools in `mise.toml`.
- Code navigation (AGT-14) loads from `.claude/skills/navigation` once the folder is trusted. A session started with `-p` in a folder that was never trusted has none, and says nothing about it.
