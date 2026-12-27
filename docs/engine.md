# What the engine promises

**Status:** Approved by the maintainer on 27 December 2026, with every recommended choice.

The engine takes an alert, contacts people in order, and keeps trying until someone answers or the alert is clearly marked unanswered. This page says what that means. The model is written, and the code is not.

## The life of an alert

1. A sender, usually an agent, sends an alert with a key, such as `database-down`.
2. The engine saves it, sets the first timer and says **accepted**.
3. It contacts the first person in the plan, and waits.
4. Without an answer, it contacts the next person. After the last one it starts again, up to a limit.
5. The alert ends in one of three ways: **acknowledged** by a person, **resolved** by the sender, or **unanswered** when the plan runs out.

A plan is an ordered list of steps. Each step says who to contact, how, and how long to wait.

## Promises

| Code | Promise | How it would be shown |
| --- | --- | --- |
| ENG-1 | An accepted alert is never lost | Model, proof, and stops at every point |
| ENG-2 | Every accepted alert ends as acknowledged, resolved or unanswered. None waits without a timer | Model and proof |
| ENG-3 | Nobody is skipped: a step starts only when the one before it ran out of time or failed | Proof |
| ENG-4 | After an alert is acknowledged or resolved, no new contact starts. A message already on its way can still arrive | Model and proof |
| ENG-5 | A person may be contacted twice for the same step, but never zero times without a record | Model, and crash tests |
| ENG-6 | If a channel refuses a message, the engine goes to the next step at once and doesn't wait | Proof and tests |
| ENG-7 | An alert with the same key joins the open one, and doesn't start a second round of contact | Proof |
| ENG-8 | Every attempt, answer and failure is saved with its time, and can be read later | Proof and tests |
| ENG-9 | One broken alert, person or stored record never delays another alert (F-16) | Simulation |
| ENG-10 | A second mechanism finds overdue alerts if a timer never fires (F-10) | Simulation, and a test on Cloudflare |
| ENG-11 | A new version reads everything the previous one saved, and going back is safe | Tests with saved data from each version |

## What it can't promise

- **That a person saw the message.** It knows only that the channel took it. That is why it goes on until someone answers.
- **Anything while Cloudflare is down.** The sender gets no "accepted", and has to try another way. A standby elsewhere is a later idea.
- **Exact times.** Timers can be late. The limit that is acceptable has to be measured first.

## Choices made

| Question | Chosen | Why | Not chosen |
| --- | --- | --- | --- |
| What happens after the last person? | Repeat the plan up to three times, then mark the alert unanswered and tell the sender | An alert must end, and an endless loop hides that nobody answers | Repeat until someone answers |
| Who may acknowledge? | Anyone in the plan, with a link or button made for that alert | The first person awake can act | Only the person being contacted |
| Does an acknowledged alert come back? | Yes, if it isn't resolved within a time that the plan sets. Off unless it is set | People fall asleep after pressing a button | Never |
| What if the same key arrives after the alert ended? | A new alert starts | The problem came back | It is ignored for a while |
| Library or app first? | A library with the smallest app that uses it | The core stays small and provable, and the app shows that it works | Either one alone |
| First channel? | Telegram | Free, instant, with buttons, and testable without a phone contract | Email: easy, but it doesn't wake anyone |
| One storage object, or one for each alert? | One for each alert, measured first | One broken alert can't touch another (ENG-9) | One shared object, as in the example. It costs less CPU time |
| Free or paid Cloudflare plan? | Keep to the free plan's 10 ms as the goal, and measure in the first week | Anyone can then run it for nothing. The example went over it at times (F-19) | Require the paid plan |

## What the model shows

[`spec/engine.qnt`](../spec/engine.qnt) describes one alert, with crashes at every point, timers that fire at any moment, and answers that arrive while a message is on its way. ENG-1 to ENG-5 and ENG-7 hold in every state of a small version: two contacts, two rounds and one crash. They also hold in 20,000 random histories of a larger one: three contacts, two rounds and two crashes.

It settles these rules for the code:

- **Set the new timer, then save the alert, then remove the old timer.** Any other order can leave an alert with no timer after a crash.
- **Every timer, button and message names its round and step.** An old one must not touch a newer step.
- **A step that runs out of time before its message was taken is saved as failed.** Otherwise a person is missed without a record.

It doesn't cover several alerts at once (ENG-9), a timer that never fires (ENG-10), saved data of older versions (ENG-11), or how long anything takes. That an alert always ends (ENG-2) follows from two things: whatever is still to happen has a timer, and each such timer moves the alert on.

## Not in the first version

Rotations and calendars, teams, sign-in, a web page, phone calls, and more than one channel. A plan names people directly.

## Order of work

1. Measure the cost of one object for each alert on Cloudflare, with made-up alerts.
2. Write the requirements for the first version, each with a pass check.
3. Build the core, then the Telegram channel, then a demo.
