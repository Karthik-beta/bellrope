# Install Bellrope

**You can't install a working pager yet.** This is the outline of the guide for KEEP-6: an agent installs Bellrope in an empty Cloudflare account, from the documents alone, in 15 minutes. Nobody has tried it, and nobody has measured the time. Written on 27 December 2026.

What exists today is the engine with Telegram, tested only with a pretend one. The maintainer [deploys it](recipes.md#deploy-the-skeleton).

## Steps

| Step | Who | What is still missing |
| --- | --- | --- |
| 1. Create a Cloudflare account and choose its `workers.dev` name | A person | A check that the free plan is enough. It is measured in milestone 13 (KEEP-5) |
| 2. Create a Cloudflare token | A person | The smallest set of permissions that works. Cloudflare's own template [Edit Cloudflare Workers](https://developers.cloudflare.com/fundamentals/api/reference/template/) gives more than Bellrope needs |
| 3. Create a Telegram bot with [BotFather](https://core.telegram.org/bots/features) | A person | A first try with a real bot (milestone 15) |
| 4. Store both tokens where the agent's commands find them, and never in a chat | A person | One command that asks for the Telegram token and stores it. Today they go into [a file outside the repository](recipes.md#deploy-the-skeleton) |
| 5. Get Bellrope | The agent | A release. Today it has to be built from the repository with every pinned tool, and the time that takes in an empty environment hasn't been measured |
| 6. Write the plan: who is contacted, and how long to wait | The person decides, the agent writes the file | Nothing: [the plan file](plan.md) is checked before each deployment |
| 7. Create a secret for each sender | The agent | Nothing: [the recipe](recipes.md#deploy-the-skeleton) says how |
| 8. Deploy | The agent, once the person approves | Nothing: `mise run deploy` |
| 9. Tell Telegram the Worker's address and their shared secret | The agent | One command. Today it is [a script to copy](recipes.md#deploy-the-skeleton) |
| 10. Connect each person: they send the bot a code and get a test message | Each person | Nothing: [connect a person](recipes.md#connect-a-person). It hasn't been tried with a real bot |
| 11. Send a made-up alert, answer it on a phone, and read it back | The agent sends, a person answers | [Sending and reading](alerts.md) work, and answering works with a pretend Telegram |

A person is needed for steps 1 to 4 and 10, and for the answer in step 11. An agent must never see a password, and shouldn't see the tokens.

## Before this becomes a guide

- **What the 15 minutes cover isn't decided.** The person's own steps depend on Cloudflare and Telegram. Proposal: the time starts when both tokens are stored.
- **How to undo it** needs its own section. `mise run destroy` deletes the Worker and every saved alert for good.
- **The test** is a fresh agent session with an empty account and only the documents. It needs an account from the maintainer.
