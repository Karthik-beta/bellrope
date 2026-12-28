# Send an alert

One request starts an alert. Bellrope saves it, then goes through its plan step by step until someone answers or the plan runs out. It contacts people through Telegram. Only one person has tried it on a phone, so don't rely on it for real problems.

You need two values, given as environment variables:

- `ALERT_URL`: where Bellrope runs, such as `http://127.0.0.1:8787`
- `SENDER_SECRET`: your sender's own secret, which every request must carry

## Send

Choose a key of 1 to 64 letters, digits or hyphens that names the problem. The text is required, and has at most 3,000 characters. It goes to the people in [the plan](plan.md), so leave out passwords and tokens.

While the alert is open, sending the same key again returns that alert and starts nothing new. After it ended in any way, the same key starts a new round.

```sh
curl --silent --show-error --fail --request POST \
  --header "Authorization: Bearer $SENDER_SECRET" \
  --header "Content-Type: text/plain" \
  --data "The database on the test server doesn't answer" \
  "$ALERT_URL/pager/database-down"
```

An answer like this one means **accepted**. The alert was saved, and its timer set, before the answer was sent:

```json
{ "status": "open", "round": 1798370000000, "step": 0, "history": [{ "at_ms": 1798370000000, "what": "opened", "round": 1798370000000, "step": 0 }] }
```

Any other answer, or none, means that you can't rely on it. Send the same key again. That is safe while the alert is open, because it is never started twice. If someone answered in the meantime, the same key contacts everyone again.

## Read

```sh
curl --silent --show-error --fail \
  --header "Authorization: Bearer $SENDER_SECRET" \
  "$ALERT_URL/pager/database-down"
```

| `status` | Meaning |
| --- | --- |
| `open` | The plan is still running |
| `acknowledged` | A person answered, and nobody else is contacted. If the plan says so, the alert comes back later |
| `resolved` | The sender or a person said that the problem is over |
| `unanswered` | The plan ran out. Everyone in it gets one last message, so find another way |

`history` lists every attempt and answer with its time, in milliseconds since 1970: `opened`, `taken` (Telegram took the message, which doesn't show that anyone read it), `refused`, `timed out`, `missed`, `acknowledged` and `resolved`. `step` counts from zero. `round` is higher each time the same key starts again. Only the latest 400 lines are shown, which is more than one round can have. An alert is deleted 30 days after it ended.

## Check until someone answers

Accepted doesn't mean that a person knows. If Bellrope, Cloudflare or Telegram stops working, nothing inside Bellrope can say so. Whoever sends an alert has to notice, also when [the heartbeat](install.md#get-a-warning-when-bellrope-stops) is on: it doesn't show a problem with Telegram or with one alert.

1. Before you send, know how long the problem can wait, and how to reach a person without Bellrope.
2. Read the alert every five minutes until its `status` is `acknowledged` or `resolved`.
3. Use the other way at once if the alert is `unanswered`, if the time is over, or if Bellrope gives no good answer to two requests in a row.

If you have no other way to reach a person, say so to whoever gave you the task, before you rely on Bellrope.

## Resolve

Do this as soon as the problem is over, so that nobody else is contacted. A message that is already on its way can still arrive.

```sh
curl --silent --show-error --fail --request POST \
  --header "Authorization: Bearer $SENDER_SECRET" \
  "$ALERT_URL/pager/database-down/resolve"
```

The answer has `"status":"resolved"`. An alert that already ended as `unanswered` stays that way.

## When it fails

| Status | Meaning | What to do |
| --- | --- | --- |
| 400 | The key has other characters, or the text is missing | Correct it. Nothing was saved |
| 401 | The secret is missing or wrong | Correct it. Nothing was saved |
| 404 | There is no alert with this key, or the address is wrong | Correct the key or the address |
| 405 | The address doesn't take this kind of request | Use the commands above |
| 413 | The text is too long | Shorten it. Nothing was saved |
| 429 | You started too many alerts: 25 at once, then one every 144 seconds, or fewer if the plan has more than 8 steps | Wait as many seconds as the header `Retry-After` says, then send it again |
| 500 | The alert can't be read or saved, nobody in the plan is connected, or the list of people is damaged, which only the owner can repair. The answer says which. Storage may be full, or Cloudflare's free plan used up until 00:00 UTC | It wasn't accepted. Send it again, and find another way if that fails too. In rare cases it was saved all the same, and people are contacted |
| Any other, with a page from Cloudflare | Bellrope didn't run, for example because the free plan's daily requests are used up (error 1027) | It wasn't accepted. Find another way, and send it again after 00:00 UTC |
