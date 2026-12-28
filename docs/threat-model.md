# Threat model

A list of what could go wrong on purpose. It covers a public repository, senders, and alerts that go to people through Telegram.

## What is worth protecting

- Alerts: none may be lost, invented or changed.
- The Cloudflare account and its token.
- Texts, names and chat numbers: they are private.
- What people run: the code and the tools that build it.

## Threats

| Code | Threat | What stands in the way | What is left |
| --- | --- | --- | --- |
| THR-1 | Someone sends fake alerts | Each sender has its own secret, compared in constant time (SEND-4). A wrong one gets 401 and saves nothing, and the alerts of one sender are limited (SEND-6) | Requests aren't limited, only alerts. Every sender can read and resolve every alert whose key it knows |
| THR-2 | A secret, such as a password or a token, is put in the repository, a log or a chat | A scan before each commit and in CI (CI-6), GitHub's own scanning, a test that no log holds the secret, and request logs turned off (SKL-8) | The scan knows common formats only |
| THR-3 | A dependency or tool is malicious | Exact versions, with checksums for all but Rust and `worker-build`, install scripts blocked unless listed (CI-3), a short list for the core (ARC-4), and no secrets in the dev container | New releases are accepted at once until the seven-day wait is on (CI-4) |
| THR-4 | An agent is misled by text in an issue, web page or package | Only the maintainer's messages are instructions. Merging, deploying and reading secrets are denied (AGT-4) | The denials are settings of the agent's own tool. They make a mistake harder, not impossible |
| THR-5 | An agent weakens a check to make it pass | Protected paths must be listed (CHT-1), removed tests need a reason (CHT-2), and each check has a broken example (CHK-6) | Contracts can be too weak from the start. A person has to read them |
| THR-6 | A hostile pull request runs code in CI | CI for pull requests has read-only access and no secrets. zizmor checks the workflows (CI-2) | It can waste CI time |
| THR-7 | The maintainer's GitHub token or the Cloudflare token leaks | Neither is in the repository or the dev container, and the Cloudflare token expires | With the GitHub token, someone can change the rules and merge. With the Cloudflare token, someone can replace or delete the Worker |
| THR-8 | A stranger finds the bot, writes to it or presses a button | Only people in the alert's plan can answer, and a stranger learns nothing about the alert (TEL-3). Only the owner makes codes. Each has 80 random bits, works once, and ends after 15 minutes (TEL-6). A wrong one gets no reply and saves nothing | Each message to the bot is a request to the Worker. Enough of them could use up the free plan's daily requests, and stop every alert. Whoever gets someone's code first is connected in their place, and the test message then doesn't reach the right person |
| THR-9 | Someone pretends to be Telegram | Each request must carry `TELEGRAM_SECRET`, compared in constant time. A secret of fewer than 32 characters is refused | The secret reaches Telegram through `setWebhook`, so Telegram knows it |
| THR-10 | The bot's token leaks | It is a secret of the Worker. No request to Telegram has its address or its error logged, and a test reads the log for it. A person enters it in a hidden prompt, and the tools never print it, also when Telegram refuses | It lies as plain text in the secrets file, where every program and agent that runs as that person can read it. With the token, someone can write to people as the bot, and can move the bot's updates to their own server. They then see the texts of alerts whose buttons are pressed, and answers no longer reach Bellrope, so it goes on contacting people. They can't answer an alert, because that needs `TELEGRAM_SECRET`. Replace the token as [the recipe](guides/recipes.md#deploy-the-worker) says |
| THR-11 | The heartbeat's address leaks | It is a secret of the Worker, entered in a hidden prompt. It is never logged, and a test reads the log for it. The calls carry nothing about alerts or people | Whoever has it can make the calls themselves, so that nobody notices when Bellrope stops |
| THR-12 | `OWNER_SECRET` leaks | It isn't in the repository, a test reads the log for it, and a sender's secret can't be the same. It has at least 32 characters and is compared in constant time. It only opens `/invite`, `/people` and `/remove`, and no answer holds a chat number | With the secret and the Worker's address, someone can list the names of who is connected, remove people and make codes. With a code and the bot, they can connect their own Telegram account under a name in the plan. They then get that person's messages, with the texts of alerts, and can acknowledge or resolve them, and the real person gets nothing. If everyone in the plan is removed, new alerts aren't accepted. These requests aren't limited. It lies as plain text in the secrets file (as in THR-10). To replace it, the owner puts a new one of at least 32 characters in that file and deploys as [the recipe](guides/recipes.md#deploy-the-worker) says, with `--secrets-file`. After 15 minutes, when old codes have ended, list the people, remove every name that doesn't belong, and [connect each person](guides/recipes.md#connect-a-person) again, because the list doesn't show whose account is behind a name |

## Not covered yet

Channels other than Telegram, sign-in and many users. Each needs a new look at this page before it is built.
