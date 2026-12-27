# Send an alert

One request starts an alert. Bellrope saves it, then goes through its plan step by step until someone answers or the plan runs out. **Today it contacts nobody:** Telegram isn't built, so send only made-up alerts.

You need two values, given as environment variables:

- `ALERT_URL`: where Bellrope runs, such as `http://127.0.0.1:8787`
- `ALERT_SECRET`: the secret that every request must carry

## Send

Choose a key of 1 to 64 letters, digits or hyphens that names the problem. While the alert is open, sending the same key again returns that alert and starts nothing new. After it ended in any way, the same key starts a new round.

```sh
curl --silent --show-error --fail --request POST \
  --header "Authorization: Bearer $ALERT_SECRET" \
  --header "Content-Type: text/plain" \
  --data "The database on the test server doesn't answer" \
  "$ALERT_URL/pager/database-down"
```

An answer like this one means **accepted**. The alert was saved, and its timer set, before the answer was sent:

```json
{ "status": "open", "round": 0, "step": 0, "history": [{ "at_ms": 1798370000000, "what": "opened", "round": 0, "step": 0 }] }
```

Any other answer, or none, means that you can't rely on it. Send the same key again. That is safe, because an open alert is never started twice.

## Read

```sh
curl --silent --show-error --fail \
  --header "Authorization: Bearer $ALERT_SECRET" \
  "$ALERT_URL/pager/database-down"
```

| `status` | Meaning |
| --- | --- |
| `open` | The plan is still running |
| `acknowledged` | A person answered. This needs Telegram, so it can't happen yet |
| `resolved` | The sender said that the problem is over |
| `unanswered` | The plan ran out. Nobody answered, so find another way |

`history` lists every attempt and answer with its time, in milliseconds since 1970: `opened`, `taken` (the channel took the message, which doesn't show that anyone read it), `refused`, `timed out`, `missed`, `acknowledged` and `resolved`. `round` and `step` count from zero.

## Resolve

Do this as soon as the problem is over, so that nobody else is contacted. A message that is already on its way can still arrive.

```sh
curl --silent --show-error --fail --request POST \
  --header "Authorization: Bearer $ALERT_SECRET" \
  "$ALERT_URL/pager/database-down/resolve"
```

The answer has `"status":"resolved"`. An alert that already ended as `unanswered` stays that way.

## When it fails

| Status | Meaning | What to do |
| --- | --- | --- |
| 401 | The secret is missing or wrong | Correct it. Nothing was saved |
| 404 | There is no alert with this key, the key has other characters, or the address is wrong | Correct the key or the address |
| 405 | The address doesn't take this kind of request | Use the commands above |
| 500 | The alert can't be read or saved | It wasn't accepted. Send it again, and find another way if that fails too |

## What isn't built yet

Checked on 27 December 2026. [The requirements](../first-version.md) say what each part will do.

| Missing | What happens today |
| --- | --- |
| The alert's text (SEND-1, SEND-5) | It is ignored. It isn't saved, and one that is missing or too long isn't refused |
| A secret for each sender (SEND-4) | Every sender uses the same one |
| A limit for each sender (SEND-6) | There is none. Later, a request above it gets 429, and the header `Retry-After` says how many seconds to wait |
| Messages to people (TEL-1) | Nobody is contacted. Without a channel, every attempt is saved as `refused` |
| A plan with names (PLAN-1) | Every alert uses the same waits, from `PLAN_WAITS_MS` in [the Worker's settings](../../crates/cloudflare/wrangler.json) |
