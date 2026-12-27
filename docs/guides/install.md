# Install Bellrope

**You can't install a working pager yet.** This is the outline of the guide for KEEP-6: an agent installs Bellrope in an empty Cloudflare account, from the documents alone, in 15 minutes. Nobody has tried it, and nobody has measured the time. Written on 27 December 2026.

What exists today is the engine without a channel. The maintainer [deploys it](recipes.md#deploy-the-skeleton), and it takes [made-up alerts](alerts.md) only.

## Steps

| Step | Who | What is still missing |
| --- | --- | --- |
| 1. Create a Cloudflare account and choose its `workers.dev` name | A person | A check that the free plan is enough. It is measured in milestone 13 (KEEP-5) |
| 2. Create a Cloudflare token | A person | The smallest set of permissions that works. Cloudflare's own template [Edit Cloudflare Workers](https://developers.cloudflare.com/fundamentals/api/reference/template/) gives more than Bellrope needs |
| 3. Create a Telegram bot with [BotFather](https://core.telegram.org/bots/features) | A person | Everything that uses it (milestone 15) |
| 4. Store both tokens where the agent's commands find them, and never in a chat | A person | One command that asks for the Telegram token and stores it |
| 5. Get Bellrope | The agent | A release. Today it has to be built from the repository with every pinned tool, and the time that takes in an empty environment hasn't been measured |
| 6. Write the plan: who is contacted, and how long to wait | The person decides, the agent writes the file | The plan file and its check (PLAN-1) |
| 7. Create a secret for each sender | The agent | Secrets for each sender (SEND-4). Today there is one for all |
| 8. Deploy | The agent, once the person approves | Nothing for the engine alone: `mise run deploy` |
| 9. Tell Telegram the Worker's address and their shared secret | The agent | Not built (TEL-3) |
| 10. Connect each person: they send the bot a code and get a test message | Each person | Not built (TEL-6) |
| 11. Send a made-up alert, answer it on a phone, and read it back | The agent sends, a person answers | [Sending and reading](alerts.md) work. Answering doesn't (TEL-1, TEL-2) |

A person is needed for steps 1 to 4 and 10, and for the answer in step 11. An agent must never see a password, and shouldn't see the tokens.

## Before this becomes a guide

- **What the 15 minutes cover isn't decided.** The person's own steps depend on Cloudflare and Telegram. Proposal: the time starts when both tokens are stored.
- **How to undo it** needs its own section. `mise run destroy` deletes the Worker and every saved alert for good.
- **The test** is a fresh agent session with an empty account and only the documents. It needs an account from the maintainer.
