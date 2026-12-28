# Write a plan

A plan says who is contacted about an alert, in which order, and how long each person has to answer. It is one text file, `crates/cloudflare/plan.txt`, and it is deployed with the Worker.

Each person connects to the bot once, with a code for their name. [The recipe](recipes.md#connect-a-person) says how. A step for someone who hasn't connected is skipped at once, as if Telegram had refused the message.

## Start

1. Copy [the example](../../crates/cloudflare/plan.example.txt) to `crates/cloudflare/plan.txt`. Git ignores that file, because it names real people.
2. Change the names and the waits.
3. Check it: `mise run plan -- crates/cloudflare/plan.txt`.

```text
step alex 5m
step sam 10m
repeat 3
return after 4h
```

Here Alex is contacted first. After five minutes without an answer it is Sam's turn, for ten minutes. All of that happens three times, and then the alert is unanswered. If someone acknowledges the alert but nobody resolves it, it starts again after four hours.

## Instructions

Each line holds one instruction. `#` starts a comment, and empty lines are allowed.

| Instruction | Meaning | Limits |
| --- | --- | --- |
| `step NAME WAIT` | Contact this person, and wait this long for an answer | 1 to 40 steps. The same person can have several |
| `repeat N` | How many times the steps run in all | 1 to 3, given once. Without it, they run once |
| `return after WAIT` | When an acknowledged alert that isn't resolved starts again | Given once. Without it, the alert never comes back |

- **A name** has lower-case letters, digits and hyphens. It is shown to the others when that person answers.
- **A wait** is a whole number with `s`, `m` or `h`, from `10s` to `24h`.

## Why these limits

| Limit | Reason |
| --- | --- |
| At least 10 seconds | The channel has ten seconds to take a message (TEL-4). A shorter step could end before that |
| At most 24 hours | A longer wait is more likely a wrong unit. The next person would hear of the alert days later |
| At most 40 steps | If the channel refuses everyone, one run contacts every step. Cloudflare's free plan allows [50 requests in one run](https://developers.cloudflare.com/workers/platform/limits/) |
| At most 5,000 bytes for the file | Cloudflare allows [5 KB for each variable](https://developers.cloudflare.com/workers/platform/limits/), read on 27 December 2026 |

## When a plan is wrong

The check lists every problem with its line, such as `plan.txt, line 2: a wait is at least 10s and at most 24h`. It never repeats the names in the file, because the same words can end up in the log.

- **Before a deployment:** `mise run deploy` runs the same check, and stops if the plan is wrong or missing.
- **In the Worker:** if a bad plan gets there another way, each new alert is refused with status 500 and the list of problems, and nothing is saved.
- **A long plan allows fewer alerts.** With more than 13 steps, repeats included, each sender may start [fewer than 600 a day](../engine.md).
- **Open alerts aren't affected.** Each keeps the plan it started with (PLAN-2), also after a good plan is deployed.
