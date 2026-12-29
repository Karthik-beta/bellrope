# Install Bellrope

Install Bellrope in your own Cloudflare account, with a Telegram bot. An agent can do most of it from this page. A person does what needs an account, a phone or a password.

**Nobody has followed this page from start to finish yet** (KEEP-6). What has been tried is [at the end](#what-has-been-tried). Until then, don't rely on it for real problems.

## Rules for the agent

- **Never ask for the bot's token, the Cloudflare token or a password,** and don't open the secrets file. The commands read it for you, and don't print secrets.
- **Leave the steps of a person to a person.** Give them the exact command, with every value filled in, and wait. This repository's settings also stop an agent from deploying and destroying.
- **After each step, do its check.** If the check fails, look at [When a step fails](#when-a-step-fails) before you go on.

Four values are used below. The agent asks for the last two and fills them in:

| Value | Meaning | Example |
| --- | --- | --- |
| `FILE` | The secrets file, outside every repository. The person chooses it | `/home/alex/bellrope-secrets.json`, `C:/Users/alex/bellrope-secrets.json` |
| `URL` | The Worker's address, which step 7 prints | `https://bellrope-skeleton.example.workers.dev` |
| `ACCOUNT_ID` | The Cloudflare account. It isn't a secret | 32 letters and digits |
| Names and waits | Who is contacted, and for how long | `alex`, five minutes |

## What you need

- A Cloudflare account. The free plan is enough for [about 3,000 alerts a day](../engine.md#what-1000-alerts-cost) with a short plan. If you depend on Bellrope, take the [paid plan](https://developers.cloudflare.com/workers/platform/pricing/), from $5 a month. On the free plan, anyone who sends the Worker or the bot very many requests can use up the daily limit, and then alerts stop until midnight UTC ([why](../decisions/0006-a-flood-of-requests.md)).
- Telegram on the phone of each person who is contacted.
- [Git](https://git-scm.com/downloads) and [mise](https://mise.jdx.dev/getting-started.html), which installs every other tool.

| System | State |
| --- | --- |
| Linux on x64 | `mise run setup` runs in CI, in a clean Debian. On a system without `apt-get`, first install a C compiler, `pkg-config` and the OpenSSL headers yourself |
| Windows on x64 | The tools run. The whole setup hasn't been tried on a clean machine. Rust needs the [C++ Build Tools](https://rust-lang.github.io/rustup/installation/windows-msvc.html). Run the agent's commands in Git Bash |
| macOS, and Linux on ARM | Doesn't work yet: `mise.lock` has no checksums for them, so mise refuses to install. Use a Linux machine or container |

## 1. Create a Cloudflare token (a person)

1. Sign in to the [Cloudflare dashboard](https://dash.cloudflare.com), or create an account.
2. Open **Workers & Pages**. The page shows [your subdomain](https://developers.cloudflare.com/workers/configuration/routing/workers-dev/), which becomes part of the Worker's address, and lets you change it. Copy the [account ID](https://developers.cloudflare.com/fundamentals/account/find-account-and-zone-ids/) and give it to the agent.
3. [Create a token](https://developers.cloudflare.com/fundamentals/api/get-started/create-token/) from scratch, not from a template. Give it one permission, **Account, Workers Scripts, Edit**, only for this account, and let it expire after 7 days.
4. Keep the token in a password manager. You enter it in step 7, and the agent never needs it.

**Check:** the token's summary shows one permission and one account.

Why one permission is enough, from Cloudflare's documentation read on 28 December 2026: `Workers Scripts Write`, which the dashboard calls Edit, is accepted for [uploading a Worker](https://developers.cloudflare.com/api/resources/workers/subresources/scripts/methods/update/), [its schedule](https://developers.cloudflare.com/api/resources/workers/subresources/scripts/subresources/schedules/methods/update/), [its workers.dev address](https://developers.cloudflare.com/api/resources/workers/subresources/scripts/subresources/subdomain/methods/create/), [the account's subdomain](https://developers.cloudflare.com/api/resources/workers/subresources/subdomains/methods/update/) and [deleting it](https://developers.cloudflare.com/api/resources/workers/subresources/beta/subresources/workers/methods/delete/). The [list of permissions](https://developers.cloudflare.com/fundamentals/api/reference/permissions/) has none for Durable Objects. **This hasn't been tested with a real token.** If Cloudflare refuses it, use the template [Edit Cloudflare Workers](https://developers.cloudflare.com/fundamentals/api/reference/template/), which allows more than Bellrope needs, and report it.

## 2. Create a Telegram bot (a person)

Send `/newbot` to [@BotFather](https://t.me/BotFather), and choose a name and a username. It answers with the bot's token. Whoever has it controls the bot, so don't paste it into a chat with an agent.

**Check:** BotFather's answer has a token such as `110201543:AAH...`.

## 3. Get Bellrope (the agent)

There is no release yet, so it is built from the repository:

```sh
git clone https://github.com/Karthik-beta/bellrope
cd bellrope
mise trust
mise run setup
mise exec -- node tools/worker.mjs build
```

Run everything below in this folder. The last command builds the Worker once, so that a problem shows now and not in front of the person. Nothing is deployed.

**Check:** `setup` ends with `Setup finished`, and `crates/cloudflare/build/index.js` exists.

## 4. Create the secrets file (a person)

Run this in your own terminal, in the folder `bellrope`. It asks for the bot's token and doesn't show it. It makes the other secrets itself, and one for a first sender called `agent`:

```sh
mise run setup:secrets -- FILE
```

On Windows, use Windows Terminal with PowerShell for this, because some Git Bash windows aren't a real terminal for it.

The file holds the secrets as plain text. On Linux only you can read it. On Windows it has the access rights of its folder, so keep it in your own user folder. A program that runs as you can read it, and so can an agent.

**Check:** it prints `Saved FILE`. It refuses to replace a file that exists, and a place inside a repository.

## 5. Write the plan (the person decides, the agent writes)

Ask who is contacted, in which order, and how long each person has to answer. Then write it, as [the plan guide](plan.md) says:

```sh
cp crates/cloudflare/plan.example.txt crates/cloudflare/plan.txt
```

Change the names and waits in `crates/cloudflare/plan.txt`, and check it:

```sh
mise run plan -- crates/cloudflare/plan.txt
```

**Check:** it prints `can be used`, and the person agrees with the plan.

## 6. Add more senders, if you need them (the agent)

Each program or agent that sends alerts gets its own secret, so that one can be replaced without the others. The first one, `agent`, is there already.

```sh
mise run setup:sender -- FILE backup
```

**Check:** it prints `Added backup`. The person gives the secret to that program, from the file.

## 7. Deploy (a person)

Run this in your own terminal, in the folder `bellrope`. The first command waits for you to paste the Cloudflare token and press Enter, and shows nothing.

On Linux, or in Git Bash:

```sh
read -rs CLOUDFLARE_API_TOKEN && export CLOUDFLARE_API_TOKEN
export CLOUDFLARE_ACCOUNT_ID=ACCOUNT_ID
mise run deploy -- --secrets-file FILE
unset CLOUDFLARE_API_TOKEN
```

In PowerShell 7:

```powershell
$env:CLOUDFLARE_API_TOKEN = Read-Host -MaskInput
$env:CLOUDFLARE_ACCOUNT_ID = "ACCOUNT_ID"
mise run deploy -- --secrets-file FILE
Remove-Item Env:CLOUDFLARE_API_TOKEN
```

If the account has no `workers.dev` subdomain yet, the command asks for one. Give the agent the address that it prints, which ends in `.workers.dev`.

**Check (the agent):** this prints `401`, because the request has no secret. It means that the Worker runs and can read its senders. A new address can take some minutes. So can the first check for late alerts, which then runs each minute. Until then, an alert whose timer is lost waits longer.

```sh
curl --silent --output /dev/null --write-out '%{http_code}\n' URL/pager/check
```

## 8. Connect Telegram (the agent)

```sh
mise run setup:telegram -- FILE URL
```

It gives Telegram the Worker's address and their shared secret, and then asks Telegram what it kept.

**Check:** it prints a line such as `@your_bot sends messages and button presses to URL/telegram`, and ends without an error. It may also show an old failed delivery. One from before this step doesn't matter.

## 9. Connect each person (the agent, then each person)

For each name in the plan:

```sh
mise run setup:invite -- FILE URL alex
```

It prints a link that works once, for 15 minutes. Give it only to that person. Whoever opens it first is connected under that name. They open it on their phone and press **Start**.

**Check:** the person sees a test message from the bot. A step for someone who isn't connected is skipped.

`mise run setup:people -- FILE URL` lists who is connected, and `mise run setup:remove -- FILE URL NAME` [removes a person](recipes.md#remove-a-person).

## 10. Send a made-up alert (the agent sends, a person answers)

Tell the person that a test is coming. This reads the sender's secret from the file without showing it:

```sh
export ALERT_URL=URL
export SENDER_SECRET=$(grep -o 'agent [0-9a-f]\{64\}' FILE | head -n 1 | cut -d ' ' -f 2)
curl --silent --show-error --fail --request POST \
  --header "Authorization: Bearer $SENDER_SECRET" \
  --data "A made-up alert, to test the installation" \
  "$ALERT_URL/pager/install-test"
```

The person presses the button to resolve it. Then read it back, in the same shell:

```sh
curl --silent --show-error --fail \
  --header "Authorization: Bearer $SENDER_SECRET" "$ALERT_URL/pager/install-test"
```

**Check:** the first answer has `"status":"open"`. The second has `"status":"resolved"`, and its `history` has `taken` and `resolved`. Bellrope is installed. [Send an alert](alerts.md) says how to use it.

## When a step fails

| What you see | What to do |
| --- | --- |
| mise says that the configuration isn't trusted | Run `mise trust` in the folder `bellrope` |
| mise says that a tool isn't in the lockfile | The system isn't supported yet. See [What you need](#what-you-need) |
| `A person has to run this in a terminal` | An agent ran step 4, or the window isn't a real terminal. The person runs it, on Windows in PowerShell |
| `already exists, and nothing was changed` | The secrets file is there. Use it. If only the token is wrong, a person adds `--replace-token`. To start over, a person moves the file away |
| The deployment names a missing secret | Add `--secrets-file FILE` to the command |
| `Authentication error` or code 10000 from Cloudflare | The token is wrong, expired, or for another account, or it needs more permissions. See [step 1](#1-create-a-cloudflare-token-a-person) |
| 404 from the check in step 7 | The address is wrong, or not ready. Compare it with the one from the deployment, and wait a few minutes |
| 500 from the check in step 7 | A line in `SENDERS` is wrong. Cloudflare's log for the Worker names it |
| `Telegram refused getMe` | The token is wrong. A person runs step 4 again with `--replace-token`, and then step 7 |
| `Failed to resolve host` from Telegram | See [below](#telegram-cant-find-the-address) |
| 401 from `setup:invite` | The deployed secrets aren't those in the file. Repeat step 7 with the file |
| No test message in step 9 | The code was used or is too old, so make a new link. If that fails too, repeat step 8 and read its last line: it shows why Telegram couldn't deliver |
| The alert's history says `refused` | That person isn't connected, or has blocked the bot. Repeat step 9 |

If the same step fails twice, stop. Tell the person what you ran and what it answered.

### Telegram can't find the address

This happened on one deployment: a new `workers.dev` name worked everywhere else, but Telegram couldn't resolve it. Wait a few minutes and repeat step 8. If it still fails:

```sh
mise run setup:telegram -- FILE URL --fixed-ip
```

This looks the address up on your machine and tells Telegram to use that IP address, without asking for the name again. **The risk:** Cloudflare can change the IP address at any time. Then button presses stop arriving, and Bellrope goes on contacting people. So repeat step 8 without the option a day later, which removes the fixed address, and check that a button still works.

## Undo everything (a person)

1. **Remove the Worker.** Enter the Cloudflare token as in step 7, and run `mise run destroy` in place of `mise run deploy`. It deletes the Worker, every saved alert and every connection, and can't be undone. It may warn that it can't read key-value storage, which Bellrope doesn't use. The Worker is gone from **Workers & Pages** when it worked.
2. **Remove the bot.** Send `/deletebot` to [@BotFather](https://t.me/BotFather). This can't be undone. Until then, Telegram keeps the old address.
3. **Delete the Cloudflare token** in the dashboard.
4. **Delete the secrets file and the folder `bellrope`,** which has the plan with people's names. mise and the tools that it installed stay.

The `workers.dev` subdomain and the Cloudflare account stay.

## Get a warning when Bellrope stops

Bellrope can't tell anyone that Bellrope itself has stopped. If you turn on the heartbeat, it calls an address of your choice once a minute, and a service outside Bellrope warns you when the calls stop. This is optional, and off until you set it.

1. **Choose a service (a person).** It must give you an `https://` address that expects a call each minute, and warn you when none comes. Let it warn you by something other than Telegram, such as email or a phone call, and after about five minutes without a call. Don't run it in the same Cloudflare account.
2. **Set the address (a person).** Treat it as a secret, because whoever has it can hide that Bellrope stopped. Run this in your own terminal. It asks for the address and doesn't show it:

   ```sh
   mise run setup:heartbeat -- FILE
   ```

3. **Deploy with the file (a person),** as in step 7.

**Check:** the service shows a call within two minutes. If not, Cloudflare's log for the Worker has an entry with `no heartbeat` each minute.

To stop it, run `mise run setup:heartbeat -- FILE --off` and deploy with the file. Removing the line from the file isn't enough, because a deployment keeps the old address.

| It shows | It doesn't show |
| --- | --- |
| Cloudflare is down, or the Worker was removed | Telegram is down, or refuses the bot |
| The check each minute stopped, or a new version broke it | One alert that is stuck |
| Storage can't be read or written, for example because the free plan's daily limit ran out | Requests from senders are refused while the check still runs |

So whoever sends an alert still has to [check until someone answers](alerts.md#check-until-someone-answers).

## Later changes

- **A new plan:** repeat steps 5 and 7, without `--secrets-file`.
- **Secrets, the bot's token and going back:** see [Deploy the Worker](recipes.md#deploy-the-worker).

## What has been tried

| Part | State on 28 December 2026 |
| --- | --- |
| The commands of steps 4, 6, 8 and 9 | Tests with a pretend Telegram and a pretend Worker. Step 8 also worked once with the real ones, without `--fixed-ip`. Nobody has typed a token in a real terminal yet |
| `--fixed-ip` | A test. The same setting, made by hand, worked on one deployment |
| Deploying, connecting one person, and answering on a phone | Done by the maintainer. The permissions of that token aren't written down |
| The token with one permission | Not tried |
| The heartbeat | Tests with a pretend service. Not tried with a real one |
| Removing everything | The command has been used. The whole list hasn't been tried |
| An empty Cloudflare account, and a fresh agent | Not tried |
| 15 minutes | Not measured. It isn't decided what they cover. Proposal: they start after step 2, once the person has both tokens |
