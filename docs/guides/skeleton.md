# Send an alert to the skeleton

The skeleton is a small server that accepts one kind of fake alert, saves it, and counts it once about ten seconds later. It doesn't contact anyone.

You need two values, given as environment variables:

- `ALERT_URL`: where the skeleton runs, such as `http://127.0.0.1:8787`
- `ALERT_SECRET`: the secret that every request must carry

## Send

Choose an ID of 1 to 64 letters, digits or hyphens. Sending the same ID again changes nothing.

```sh
curl --silent --show-error --fail --request POST \
  --header "Authorization: Bearer $ALERT_SECRET" \
  "$ALERT_URL/alerts/disk-full-1"
```

The answer is `{"count":0,"counted":false}`. The alert was saved before this answer was sent.

## Confirm

```sh
curl --silent --show-error --fail \
  --header "Authorization: Bearer $ALERT_SECRET" \
  "$ALERT_URL/alerts/disk-full-1"
```

After about ten seconds the answer changes to `{"count":1,"counted":true}`.

## When it fails

| Status | Meaning |
| --- | --- |
| 401 | The secret is missing or wrong |
| 404 | There is no alert with this ID, or the address is wrong |
