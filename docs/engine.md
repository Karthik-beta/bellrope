# What the engine promises

**Status:** Approved by the maintainer on 27 December 2026, with every recommended choice.

The engine takes an alert, contacts people in order, and keeps trying until someone answers or the alert is clearly marked unanswered. This page says what that means. The model is written, the core is proven, and it runs in Cloudflare's local runtime with a pretend Telegram. It is deployed for tests, where one person has answered alerts on a phone.

## The life of an alert

1. A sender, usually an agent, sends an alert with a key, such as `database-down`, and a short text.
2. The engine saves it, sets the first timer and says **accepted**.
3. It contacts the first person in the plan, and waits.
4. Without an answer, it contacts the next person. After the last one it starts again, up to a limit.
5. The alert ends in one of three ways: **acknowledged** by a person, **resolved** by the sender, or **unanswered** when the plan runs out.

A plan is an ordered list of steps. Each step says who to contact, how, and how long to wait.

## What a sender sends

`POST /pager/KEY` starts an alert, with a short text as the plain body. `GET /pager/KEY` reads it, and `POST /pager/KEY/resolve` ends it. Every request carries `Authorization: Bearer SECRET`, with the sender's own secret (SEND-4). All senders share the keys, so each of them can read and resolve every alert whose key it knows.

The text has at most 3,000 characters, counted as Telegram counts them, so that it fits in one message with the rest. It is saved in the same change as the alert. While the alert is open, a second request with its key keeps the first text.

A refused request saves nothing (SEND-5):

| Status | Meaning |
| --- | --- |
| 400 | The key isn't 1 to 64 letters, digits or hyphens, or the text is missing, blank or not UTF-8 |
| 401 | The secret is missing or wrong |
| 404 | There is no alert with this key, or the address is wrong |
| 413 | The text is too long |
| 429 | This sender started too many alerts. The `Retry-After` header says how many seconds to wait |
| 500 | The alert can't be read or saved, the plan or the list of senders is wrong, nobody in the plan is connected, or the list of people is damaged (FAIL-12). It isn't accepted, but [it can have been saved](failures.md) (FAIL-4) |

With a plan of up to 8 steps, repeats included, a sender can start 25 alerts at once, and then one every 144 seconds, which is 600 a day (SEND-6). A longer plan stores more for each alert, so it allows fewer: with the longest, 120 steps, it is 3 at once and 78 a day. A request that joins an open alert counts too. Reading and resolving don't. That uses about a fifth of the free plan's stored rows with [the plan that was measured](#what-1000-alerts-cost). By estimate, one sender stays below the whole of them with every plan. Several busy senders together can still use them up. The count is saved, at one stored row for each start, so it survives a restart. The limit covers alerts, not requests: a sender that sends 100,000 requests in a day still uses up the free plan, even if all are refused.

## What a person gets

Each step sends one Telegram message to one person: the alert's text, its key, and buttons to acknowledge or resolve it (TEL-1).

- **Connecting comes first.** Only the owner can make a code for a name in the plan: `POST /invite`, with `Authorization: Bearer OWNER_SECRET` and the name as the body. The person sends the code to the bot within 15 minutes, and gets a test message (TEL-6). A wrong code gets no reply.
- **Someone who hasn't connected counts as a refusal.** The next person is contacted at once, and the log says which step it was, without the name. If nobody in the plan is connected, a new alert isn't accepted, so that its sender finds another way.
- **The owner can remove a person** with `POST /remove` and the name, and list who is connected with `POST /people` (TEL-7). Both take the owner's secret. The list has names, never chat numbers. A removed person counts as someone who hasn't connected.
- **A refused message is tried again while its step waits** (ENG-6): 30 seconds, 2 minutes, 8 minutes and so on after the step started, and once more when its time is over. The history shows the first refusal and the success, and the log shows every try.
- **Only one run sends at a time.** The alarm and the check each minute can both start one, and a slow Telegram makes a run longer than a minute. The second one looks again after 30 seconds. A run that shows no sign of life for that long counts as stopped.
- **A message that was on its way when someone answered is still in the history** (ENG-8), after the answer. It changes nothing else.
- **A message that goes out late still leaves time to answer.** If it is late by more than a minute, or by half the step's wait, the wait starts again. So an outage doesn't use up a step.
- **A button counts only for people in the plan, and only in its own round** (TEL-2, TEL-3). Anyone else reads that nothing changed.
- **After an answer, the earlier messages of the round show who it was** (TEL-5). Each is changed once. If Telegram refuses, that message keeps its buttons, and the answer still counts. If the same key has started a new round by then, the message says "This was an earlier alert." instead of its old text, which is no longer stored.
- **An open alert keeps the people it started with,** also after a new plan is deployed (PLAN-2). How to reach them is looked up each time.
- **The last message goes to everyone in the plan** (PLAN-5). It is saved who has it, so a second try reaches only the others. A stop between the two can still repeat it for one person.

Cloudflare's free plan allows 50 requests in one run. A run sends or changes at most 40 messages and needs two more requests, for the chat numbers and for the list of open alerts. What is left goes out in the next run, which starts at once. The last message gets a run of its own.

## Promises

| Code | Promise | How it would be shown |
| --- | --- | --- |
| ENG-1 | An accepted alert is never lost | Model, proof, and stops at every point |
| ENG-2 | Every accepted alert ends as acknowledged, resolved or unanswered. None waits without a timer | Model and proof |
| ENG-3 | Nobody is skipped: a step starts only when the one before it ran out of time or failed | Proof |
| ENG-4 | After an alert is acknowledged or resolved, no new contact starts. A message already on its way can still arrive | Model and proof |
| ENG-5 | A person may be contacted twice for the same step, but never zero times without a record | Model, and crash tests |
| ENG-6 | If a channel refuses a message, the engine goes to the next step at once. Before the plan repeats or ends, it first waits as long as that step would have waited for an answer, and tries the refused message again during that time | Model, proof and tests |
| ENG-7 | An alert with the same key joins the open one, and doesn't start a second round of contact | Proof |
| ENG-8 | Every answer, the first refusal of each message and the time it was taken are saved, and the latest 400 lines can be read later. More tries of a refused message, and the tries of the last message, are not saved | The model of overlapping events, and tests |
| ENG-9 | One broken alert, person or stored record never delays another alert (F-16) | Simulation |
| ENG-10 | A second mechanism finds overdue alerts if a timer never fires (F-10) | Simulation, and a test on Cloudflare |
| ENG-11 | A new version reads everything the previous one saved, and going back is safe | Tests with saved data from each version |

## What it can't promise

- **That a person saw the message.** It knows only that the channel took it. That is why it goes on until someone answers.
- **Anything while Cloudflare is down.** The sender gets no "accepted", and has to try another way. It also [checks until someone answers](guides/alerts.md#check-until-someone-answers), because an open alert stops too. An optional [heartbeat](guides/install.md#get-a-warning-when-bellrope-stops) lets an outside service warn a person. A standby elsewhere is a later idea.
- **Exact times.** Timers can be late. The limit that is acceptable has to be measured first.

## Choices made

| Question | Chosen | Why | Not chosen |
| --- | --- | --- | --- |
| What happens after the last person? | Repeat the plan up to three times, then mark the alert unanswered and tell the sender | An alert must end, and an endless loop hides that nobody answers | Repeat until someone answers |
| Who may acknowledge? | Anyone in the plan, with a link or button made for that alert | The first person awake can act | Only the person being contacted |
| Does an acknowledged alert come back? | Yes, if it isn't resolved within a time that the plan sets. Off unless it is set | People fall asleep after pressing a button | Never |
| What if the same key arrives after the alert ended? | A new alert starts | The problem came back | It is ignored for a while |
| What if the channel refuses everyone? | The next person is tried at once, but the plan waits before it repeats or ends | A failure of a few seconds can't use up the whole plan. Decided on 27 December 2026. Since 28 December 2026 the refused message is also tried again during that wait, because it can be the only one | Repeat at once, or hold up the next person with more tries |
| Library or app first? | A library with the smallest app that uses it | The core stays small and provable, and the app shows that it works | Either one alone |
| First channel? | Telegram | Free, instant, with buttons, and testable without a phone contract | Email: easy, but it doesn't wake anyone |
| One storage object, or one for each alert? | One for each alert, measured first | One broken alert can't touch another (ENG-9) | One shared object, as in the Phase 0 example. It costs less CPU time |
| Free or paid Cloudflare plan? | Keep to the free plan's 10 ms as the goal, and measure in the first week | Anyone can then run it for nothing. The Phase 0 example went over it at times (F-19) | Require the paid plan |

## What the model shows

[`spec/engine.qnt`](../spec/engine.qnt) describes one alert, with crashes at every point, timers that fire at any moment, and answers that arrive while a message is on its way. ENG-1 to ENG-7 hold in every state of a small version: two contacts, two rounds and one crash. They also hold in 20,000 random histories of a larger one: three contacts, two rounds and two crashes.

It settles these rules for the code:

- **Set the new timer, then save the alert, then remove the old timer.** Any other order can leave an alert with no timer after a crash.
- **Every timer, button and message names its round and step.** An old one must not touch a newer step.
- **A step that runs out of time before its message was taken is saved as failed.** Otherwise a person is missed without a record.

It doesn't cover several alerts at once (ENG-9), a timer that never fires (ENG-10), saved data of older versions (ENG-11), or how long anything takes. That an alert always ends (ENG-2) follows from two things: whatever is still to happen has a timer, and each such timer moves the alert on.

### What the model of overlapping events shows

[`spec/overlap.qnt`](../spec/overlap.qnt) describes one alert that handles several events at once: the alarm, the check each minute, senders and buttons. It follows Cloudflare's rules, which it links. No other event runs while the alert reads or changes its storage. Others can run while it waits for Telegram, for the list of people or for the list of open alerts. The single alarm is part of it: it can be set, moved, lost and repeated. An object can stop at any point, and a run can be silent for more than 30 seconds.

These promises hold in every state of two small versions, and in 20,000 random histories of a larger one: ENG-1 to ENG-5, ENG-8, ENG-10 and SIM-1. The last message only goes out while the alert is unanswered (PLAN-5).

- **It found a bug.** A run read the alert, waited for the list of people, and then sent the message, also when someone had answered meanwhile (ENG-4). The last message could go out in the same way after the alert had started again. The alert is now read again right before each message.
- **A request to resolve that arrives late can end a new round.** The model shows this when a sender starts the new round without waiting for the answer. It doesn't happen when the sender waits. The request names no round, so the pager can't tell. This is still open, as part of [FAIL-11](failures.md).
- **A slow call to another part can still repeat a message.** Only Telegram has a time limit, of 10 seconds. If a run waits more than 30 seconds for the list of people or of open alerts, another run starts, and both can send. ENG-5 allows that, and the history shows it.

ENG-6 and ENG-7 are covered by the first model, and only as far as their steps are part of this one. ENG-9 and ENG-11 aren't covered, and neither are exact times or the limit of messages in one run. [`PROOFS.md`](../PROOFS.md#checked-in-every-reachable-state) says which earlier bugs the model finds.

## What one object for each alert costs

Measured on Cloudflare on 27 December 2026. Both versions got the same 60 made-up alerts, one at a time, and each alert was read once afterwards.

| | One shared object | One for each alert |
| --- | --- | --- |
| Alerts counted exactly once | 60 of 60 | 60 of 60 |
| Median time to answer | 0.42 s | 0.57 s |
| Median CPU time | 0.9 ms | 0.9 ms |
| Slowest CPU time, limit 10 ms | 7.2 ms | 8.3 ms |

So each alert gets its own object. The Phase 0 example wrote four stored rows for each alert, and the free plan allows 100,000 a day. The engine writes more, as the next section shows.

An object for each alert can't list the others. A list of open alerts is needed for ENG-10, and it is saved before "accepted" is answered (KEEP-2). Calls to the list can overtake each other, so each one carries a version that grows with the alert's history. An older one never removes an entry or makes it later (SIM-1).

## What 1,000 alerts cost

Measured on Cloudflare on 29 December 2026, on the code of [#111](https://github.com/Karthik-beta/bellrope/pull/111), with [alerts sent from CI](https://github.com/Karthik-beta/bellrope/actions/runs/52444604948). The plan had three steps of one minute, each with another made-up person. A pretend Telegram, which was a Worker too, took every message. Half of the alerts were resolved straight away. The others ran out, and then everyone got the last message.

| | Result | Free plan |
| --- | --- | --- |
| Alerts that ended as they should | 1,000 of 1,000 | |
| Requests that failed or were refused | 0 of 2,500 | |
| CPU time of the Worker, median | 1.2 ms | 10 ms |
| CPU time of the Worker, 99 of 100 | 4.3 ms | 10 ms |
| CPU time of the Worker, slowest | 14.2 ms | 10 ms |
| CPU time of the objects, average | 2.4 ms | |
| Stored rows written for each alert | 29.5 | 100,000 a day, so about 3,400 such alerts |
| Requests to objects for each alert | 19 | 100,000 a day, so about 5,400 such alerts |

So KEEP-5 is met. Cloudflare took samples of the requests, so its numbers are estimates.

A first try with 50 alerts, minutes after the copy was deployed, had 13.6 ms for 99 of 100. That was only about 400 requests, so a few slow ones decide it. No request failed.

The [first run](https://github.com/Karthik-beta/bellrope/actions/runs/52134283452) was on 27 December 2026. Nobody was connected, so every message was refused, and the last one was tried for an hour. It wrote 33 rows for each alert, and 99 of 100 requests took at most 5.3 ms. An outage of Telegram that long hasn't been measured since refused messages are tried again.

Three things aren't shown: Cloudflare gives no percentiles for the objects, no delivery time was measured, and alerts with more steps cost more.

## Not in the first version

Rotations and calendars, teams, sign-in, a web page, phone calls, and more than one channel. A plan names people directly.

## Order of work

1. Build the core, with proofs, and replay the model against it.
2. Build the adapter for Cloudflare, then Telegram, then a demo. [The requirements](first-version.md) say what each needs.
