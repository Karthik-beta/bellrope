# Failures

What happens when something breaks. An open question has to be answered before Bellrope handles a real alert.

**Decided by the maintainer on 28 December 2026:** if the whole pager stops, the sender has to notice. An optional [heartbeat](guides/install.md#get-a-warning-when-bellrope-stops) (KEEP-7) lets a service outside Bellrope notice too. It is off by default. Without it, a failure while no alert is sent stays unseen until the next one.

| Code | Failure | Expected behaviour | Shown by |
| --- | --- | --- | --- |
| FAIL-1 | The program stops at any moment | An alert that was accepted is still there and still has a timer. An alert that wasn't accepted may be sent again | PROOF-7, `pager.rs`, `simulation.rs`, and a forced restart in `pager.test.ts` |
| FAIL-2 | Cloudflare repeats a timer | The second run changes nothing, except that it removes the timer | PROOF-11, `simulation.rs`, and a repeat after a failure in `pager.test.ts` |
| FAIL-3 | A timer never fires | Cloudflare stops after an alarm has failed seven times. A check each minute wakes every alert that is more than a minute late, from a list saved before the alert was accepted. If both stop, the alert stays open. The sender notices, because it [checks until someone answers](guides/alerts.md#check-until-someone-answers). The heartbeat stops only if the check each minute does | `pager.rs`, `simulation.rs`, and `pager.test.ts`, where 99 alerts never get an alarm |
| FAIL-4 | Storage is full or refuses to save | The sender gets an error that says so, and never a success. If the alert was saved and only [the list of open alerts](engine.md#what-one-object-for-each-alert-costs) refused, people can still be contacted about it, and sending it again joins it. While the store refuses, an open alert sends nothing, because it couldn't save that it did. It [goes on afterwards](#when-storage-is-full-or-a-daily-limit-runs-out) | `pager.rs`, and a store that refuses for 16 seconds in `limits.test.ts`. Not tested against a full store |
| FAIL-5 | Cloudflare is down | The sender gets no answer and must try another way. Bellrope can't tell anyone. The sender notices, because it [checks until someone answers](guides/alerts.md#check-until-someone-answers), and reaches a person another way. The heartbeat stops too | The guide only. It can't be tested here |
| FAIL-6 | Old and new versions run side by side after a deployment | Both must read what the other saved. In milestone 1, [two of 100 alerts were saved where the new version didn't look](https://github.com/Karthik-beta/bellrope/issues/2#issuecomment-8093737100) | A plan for each change to saved data. Tested on Cloudflare on 27 December 2026: seven alerts met both versions at once, and all were kept |
| FAIL-7 | A new version is bad | One command returns to the previous version: `mise run rollback`. Cloudflare refuses it after a change to the list of Durable Object classes. Then fix the code and deploy again, and keep the old class until no version uses it | Tested on Cloudflare on 27 December 2026: a bad version was rolled back, and every alert could be read |
| FAIL-8 | One alert always fails | It is logged and tried again after 30 seconds, or sooner if a timer fires before that. If its saved record is damaged, trying again can't help and only uses up the free plan, so its alarm waits an hour. The check each minute still wakes it while it is open, so it goes on within minutes once its record can be read. The others go on, because each alert has an object of its own | `pager.rs`, a damaged alert among a hundred in `pager.test.ts`, and a damaged alert for a day in `whole_pager.rs` |
| FAIL-9 | Telegram is down, refuses the bot's token, or everyone blocked the bot | Each refusal is in the history, and refused messages are tried again. The last message goes the same way, so it can fail too. The sender can read that the alert is unanswered. The sender notices, because it [checks until someone answers](guides/alerts.md#check-until-someone-answers) | A pretend Telegram that refuses or never answers, in `answers.test.ts`. **The heartbeat goes on**, so it doesn't show this |
| FAIL-10 | The free plan's daily limit runs out | No alert can start or go on until midnight UTC, and then [they go on within minutes](#when-storage-is-full-or-a-daily-limit-runs-out). A sender gets an error. The sender notices, because it [checks until someone answers](guides/alerts.md#check-until-someone-answers). The heartbeat stops when the check can't read or write its storage. If only the Worker's own requests run out, it may go on | `pager.rs`, with an alert that can't read or write, `limits.test.ts`, and a check that can't use its storage in `pager.test.ts`. Not tested with a used-up plan |
| FAIL-11 | Calls between the parts arrive late or in the wrong order | The list of open alerts keeps what the newest call said, so an open alert stays on it (SIM-1). While an old and a new version run side by side, or after going back, an old one sends no version. It then can't remove or delay an entry that has one, and at worst an alert is woken too early. After going back to such a version, the list itself can't read an entry that has a version. It counts its alert as late and wakes it, at most 40 a minute, which also holds up alerts that are late by then. A button names its round, so a late one changes nothing. A late request to resolve names none. It would end a new round, but only if the sender started that before its request was answered | `pager.rs`, `saved.rs`, and a call that is held back in `pager.test.ts`. The late request to resolve is an [accepted limit](status.md#accepted-limits-of-phase-1), and not tested. [The model](engine.md#what-the-model-of-overlapping-events-shows) shows it |
| FAIL-12 | The stored list of people is damaged | All alerts need this one list, so nobody can be contacted. A new alert is refused with the reason, and its sender finds another way. An open alert goes through its steps without reaching anyone, and its sender notices because it [checks until someone answers](guides/alerts.md#check-until-someone-answers). The owner [starts a new list](guides/recipes.md#repair-a-damaged-list-of-people), and everyone connects again. If the list only gives no answer, a new alert is still accepted, and the list is asked again for each message | `whole_pager.rs`, with a pretend Cloudflare. Not tested in Cloudflare's runtime. The heartbeat goes on, so it doesn't show this |

## When storage is full or a daily limit runs out

This is about KEEP-8. No plan was used up and no store was filled for it: the tests use a store that is told to refuse.

### What Cloudflare documents

Read on 28 December 2026.

| Question | What the documentation says |
| --- | --- |
| Rows read (5 million a day) or written (100,000 a day) run out | Objects of the whole account [can't start until the reset](https://developers.cloudflare.com/durable-objects/platform/pricing/). A request to one that isn't running fails, even if it doesn't use storage |
| Requests to objects (100,000 a day) or their duration run out | [Further operations may fail with an error](https://developers.cloudflare.com/durable-objects/platform/pricing/). Alarms count as requests |
| Requests to the Worker (100,000 a day) run out | The sender gets [Cloudflare's own error 1027](https://developers.cloudflare.com/workers/platform/limits/#daily-requests), and Bellrope doesn't run |
| When the daily limits start again | At 00:00 UTC |
| An object's store is full | Changes [fail with `database or disk is full: SQLITE_FULL`](https://developers.cloudflare.com/durable-objects/platform/limits/). Reading and deleting still work. The limit is 10 GB, but the same page also says 1 GB for the free plan |
| Does setting an alarm count as a change? | Yes, [as one row written](https://developers.cloudflare.com/durable-objects/platform/pricing/), and it [follows the rules of other changes](https://developers.cloudflare.com/durable-objects/api/alarms/) |
| An alarm that fails | It is tried [up to six more times](https://developers.cloudflare.com/durable-objects/api/alarms/), after 2 seconds and then with longer waits. Then it is gone until a new one is set |

It doesn't say:

- which error a daily limit gives, or whether an object that is already running can go on
- whether an alarm that comes due while objects can't start is held, tried or dropped. For a [spending limit](https://developers.cloudflare.com/durable-objects/platform/spend-management/) on the paid plan, alarms are held for up to seven days
- whether the check each minute still runs after the Worker's requests ran out
- what happens when all objects together reach the free plan's 5 GB. Bellrope expects the same as for one full object

So Bellrope relies on none of these. It needs only that a refused change is an error, and that the check each minute runs again afterwards.

### What Bellrope does

- **It sends nothing that it couldn't save.** Before each message it sets the alarm for its next look, which is a change. If that is refused, nothing goes out. So a message is repeated at most once each time the store stops working: when Telegram took it just before. Until 28 December 2026, a message that was tried again went out at every try, without a limit.
- **The list of open alerts wakes it.** During the refusal the check each minute fails too, and changes nothing. The list still holds the earlier time of each alert. The first check that can write again wakes the oldest 40, whatever became of their alarms.

### How late alerts are afterwards

| Alerts that are late | All go on within | If their time came just before the reset |
| --- | --- | --- |
| 1 to 40 | 1 minute | 2 minutes |
| 41 | 2 minutes | 3 minutes |
| 100 | 3 minutes | 4 minutes |

That keeps SIM-4: two minutes, and one more for every 40 late alerts. An alert whose alarm still works is sooner.

It was measured in `pager.rs`, in memory and with a pretend clock, for an outage of three hours in which every alarm was given up. The check runs each minute there, by a copy of its rule. `limits.test.ts` shows the real check in Cloudflare's local runtime: with 46 late alerts, the first check wakes 40 and the second one the rest. The test starts the checks itself, so it doesn't show that Cloudflare starts them on time.
