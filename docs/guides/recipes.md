# Recipes

Common jobs, step by step. Each one ends with what "done" means. For every job, `mise run check:fast` passes before you push and CI passes after.

## Fix a bug

1. Find the place: `mise run find -- "words from the report"`.
2. Write a test that fails because of the bug. Keep its output for the pull request.
3. Fix the cause once, in the code that all callers share.
4. Run `mise run check:fast`.

**Done when** the new test failed before the fix and passes after it.

## Add a feature

1. Find or open its issue, and post a plan. Wait for approval if it touches the core, a contract or a protected path.
2. Write the test or contract first.
3. Put decisions in `crates/core/`, and anything that touches the outside in `crates/cloudflare/`.
4. Run `mise run check:fast`.

**Done when** the pull request shows the feature running, not only its tests.

## Add a proof

1. Write the `ensures` line in plain words first, then in Verus.
2. Break the code on purpose. `mise run prove` must fail.
3. Repair the code, and run `mise run prove` again.
4. Add the claim to `PROOFS.md` with the next PROOF code.
5. If the number of verified items went up, raise `minimumVerified` in `budgets.json`.

**Done when** the proof fails for the broken code and passes for the right code.

## Add a Quint action

1. Add the action to `spec/engine.qnt`, and to its `step`.
2. Handle it in `crates/cloudflare/tests/engine.rs`, and add it to the list in `Covered`. An action that isn't handled fails the replay.
3. Run `mise run check:one -- model`, then `mise run check:one -- unit`.

**Done when** the model check passes and the replay covers the action.

## Add a point where the code waits

This is about each `.await` in `crates/cloudflare/src/pager.rs`, `alert.rs` and `engine_object.rs`.

1. End the line with `// storage` if it only reads or changes storage, or with `// others` if other events of the same alert can run meanwhile. If the formatter moves the mark, put it on a line of its own above.
2. Run `node tools/architecture.mjs`. It says which mark is right.
3. After a wait for others, read the alert again before you act on it. Add the new wait to `spec/overlap.qnt`, and run `BELLROPE_MODEL=overlap node tools/model.mjs`.

**Done when** both checks pass.

## Change behaviour on purpose

CI runs the same 10,000 seeds of the simulator on the base and on your change (SIM-7). If someone else is contacted, or an alert ends in another way, the check fails. Other times and other numbers of rows are only reported. It compares simulated histories, so "0 changed" proves nothing about what no seed reaches.

1. Read the smallest example in the summary of the run. See both sides of it with `mise exec -- node tools/behaviour.mjs --seed N`.
2. Half of the seeds have no faults. A change that shows only with faults can come from one more write or wait, because that is a new place where something can fail. It is still a change. If you didn't mean it, correct the code.
3. If you did, add a line to the pull request's text that names the requirement which asks for it, such as `Behaviour changed: ENG-4`. Then push a commit, because running the job again keeps the old text.

"Not comparable" means that nothing was compared: for example the base can't run this change's simulator. It fails too, until the text has the line. Write `Behaviour changed: none` if you expect no change.

Both sides use the simulator of your change, so that a seed means the same on both. A change to how the simulator imitates the Worker's own files is therefore not seen.

**Done when** the check `behaviour` passes.

## Change what is stored

Alerts outlive the version that saved them, and a rollback gives them to the version before. A version that can't read an alert can't page anyone for it, so every version must read what the next one writes (ENG-11).

What is stored: the numbers in `crates/cloudflare/src/saved.rs`, for an alert and for its entry in the list of open alerts, the names `alert`, `line:`, `timer:`, `key`, `text`, `names`, `answer`, `told` and `message:` in `alert.rs`, `open:` and `checked` in `list.rs`, `full_ms` in `senders.rs`, and `people` in `telegram.rs`. The data of a button that was sent is as permanent: `Button` in `telegram.rs`. The rule covers a new field, status, kind of timer or kind of history line, and a new name.

1. **First release: read both, write the old one.** `Saved::read` learns version 2 and still reads version 1. A field that version 1 doesn't have gets a value that changes nothing. `Saved::write` stays as it is.
2. Add fixed examples of version 2 next to `version_1_stays_readable` in `crates/cloudflare/tests/saved.rs`. Never change or remove an example. A new name needs one too, and a comment there that says it between backticks, or `rules.mjs` fails.
3. Deploy it, and wait until you are sure that you won't go back to a release before it.
4. **Second release: write version 2.** Going back one release is now safe, because the first release reads it. Going back two isn't.
5. Keep reading version 1. An open or acknowledged alert can be older than 30 days.

Version 1 is fixed from the first time the engine is deployed.

**Done when** the examples of every version pass in both releases.

## Add a dependency

1. Look for a way without it: the standard library, or a package that is already here.
2. Ask the maintainer. Say what it does, who maintains it, and what it would replace.
3. Pin the exact version, and commit the lockfile with it.

**Done when** the maintainer approved it and `mise run check:fast` passes.

## Write a decision record

1. Copy the newest file in `docs/decisions/`, and give it the next number.
2. Fill in every heading. Name at least one real alternative.
3. Set its status to Proposed. Only the maintainer accepts it.

An accepted decision is never rewritten. Write a new record, and mark the old one as replaced.

**Done when** `mise run check:one -- documents` passes.

## Run the Worker

1. Run `mise run check:one -- journey`. It starts Cloudflare's runtime on this machine, sends made-up alerts to it with a pretend Telegram, stops the runtime and starts it again.

**Done when** every test passes. Nothing is deployed.

## Deploy the Worker

Only the maintainer deploys, or approves it for one session. The commands read `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` from the environment.

1. Create a bot: send `/newbot` to [@BotFather](https://t.me/BotFather) in Telegram. It answers with the bot's token.
2. Run `mise run setup:secrets -- FILE` yourself, in a terminal. `FILE` is a new file outside every repository. It asks for the bot's token without showing it, and makes the other secrets:
   - `SENDERS` has a line for each sender: its name, a space, and a secret of at least 32 characters. The first sender is called `agent`. `mise run setup:sender -- FILE NAME` adds another.
   - `OWNER_SECRET` lets you connect people, and must not be a sender's.
   - `TELEGRAM_SECRET` shows that a request comes from Telegram.
3. Write the plan in `crates/cloudflare/plan.txt`, as [the plan guide](plan.md) says. A bad plan stops the deployment before it starts.
4. Run `mise run deploy -- --secrets-file FILE`. It is refused if a secret is missing. Later deployments keep the secrets, so they don't need the option.
5. Tell Telegram where the Worker is, once: `mise run setup:telegram -- FILE URL`, with the address that the deployment printed. Repeat this when the address, the token or `TELEGRAM_SECRET` changes. If Telegram can't find the address, see [the install guide](install.md#telegram-cant-find-the-address).
6. [Connect each person](#connect-a-person) in the plan.
7. Follow [the usage guide](alerts.md) with the address that the command prints.

- **Replace a sender's secret:** run `mise run setup:sender -- FILE NAME` with the same name, and deploy with the file. Once the sender uses the new one, remove the old line and deploy again. Both must be in the file each time, because it replaces the whole list. If a line is wrong, every sender is refused, and the log names the line.
- **Replace the bot's token:** send `/token` to @BotFather, run `mise run setup:secrets -- FILE --replace-token` yourself, deploy with the file, and repeat step 5. People stay connected.
- **Get a warning when Bellrope stops:** see [the heartbeat](install.md#get-a-warning-when-bellrope-stops).
- **Go back:** `mise run rollback` returns to the previous version, with the plan it had. Saved alerts stay.
- **When Cloudflare refuses to go back:** this happens after a change to the list of Durable Object classes. Correct the code and deploy again, and keep the old class until no version uses it.
- **Remove everything:** `mise run destroy` deletes the Worker and every saved alert. This can't be undone. If the token can't read key-value storage, the command ends with `Authentication error`, although the Worker is already gone.
- **Measure what 1,000 alerts cost (KEEP-5):** one sender may start only 25 alerts at once, so this needs 40 that are only for measuring. This adds them to the secrets file without showing them:

  ```sh
  for at in $(seq 0 39); do mise run setup:sender -- FILE "measure-$at"; done
  ```

  An alert is accepted only if someone in the plan is connected, and that person would get every message. So deploy a test Worker of its own for this, with `TELEGRAM_URL` set to an address where nobody answers, or to a small Worker that takes every message. A Worker reaches another one of the same account only with the compatibility flag `global_fetch_strictly_public`.

  Deploy with the file, then run `mise run measure -- RESULT --secrets-file FILE` with `ALERT_URL` set, and a token that can read Account Analytics. It takes about two and a half hours.

  To send from CI instead, save the Worker's address as the Actions secret `MEASURE_URL`, and only the lines that start with `measure-` as `MEASURE_SENDERS`. Start the workflow "Measure", and download its file `sent` when it ends. Then run the same command with that file as `RESULT`: it only makes the report. CI never gets the Cloudflare token.

  Afterwards, delete both Actions secrets, remove the lines that start with `measure-` and deploy again. The results are in [what 1,000 alerts cost](../engine.md#what-1000-alerts-cost).
- **Measure CPU time:** copy `wrangler.json`, set `invocation_logs` to `true` in the copy, and add `--config COPY`. Cloudflare then records callers' addresses, so send only made-up alerts, and deploy without the copy afterwards (SKL-8).

**Done when** a made-up alert is sent, and its history says `taken`.

## Connect a person

Only the owner can do this, and only while the Worker is deployed. Nobody gets a message before they connect (TEL-6).

1. Make a link for the name in the plan: `mise run setup:invite -- FILE URL alex`, with the secrets file and the Worker's address.
2. Give the person the link within 15 minutes. They open it and press Start. They can also send the code at its end to the bot as a message.
3. The bot answers with a test message. If none comes, the code was wrong or too old, so make a new one.

A new code for the same name moves that person to another Telegram account. The old account can't answer any more.

**Done when** the person sees the test message.

## Remove a person

Only the owner can do this, with the same secrets file and address as above.

1. See who is connected: `mise run setup:people -- FILE URL`. It shows names only.
2. Remove one: `mise run setup:remove -- FILE URL alex`. A link that was made for them and not yet used stops working.
3. Take their name out of the plan, and deploy it. Until then their steps are skipped.

From then on they count as someone who hasn't connected:

- A step that reaches them goes on to the next one at once, also in an open alert. The last step before the plan repeats or ends still waits its time, as after any refusal. They don't get the last message.
- Their buttons change nothing, and they read that they aren't in the plan of the alert.
- If they were already contacted and the alert waits for them, it waits until their time is over.
- Messages that they already have stay in their chat, and can still be changed to show who answered.
- A message that was being sent in the same seconds can still reach them.

If nobody in the plan is connected any more, new alerts aren't accepted. To bring a person back, connect them again.

**Done when** the list no longer has the name.

## Repair a damaged list of people

New alerts are refused with "the list of people is damaged", and `setup:people` says the same (FAIL-12). Nobody can be contacted until this is done.

1. If a deployment came just before, [go back to the version before](#deploy-the-worker) first. It may still read the list, and then nothing is lost.
2. Otherwise [connect a person](#connect-a-person). Making the link starts a new, empty list. The damaged one is kept in storage as `people-damaged`, but no command reads it.
3. Connect everyone else again too.

**Done when** `setup:people` shows everyone in the plan.

## Repair CI

1. Run `mise run explain -- PR`, or read the job `passed`. Each failure names its place, the lines of the log that matter, the command that repeats it, and the fix.
2. Repeat it here with that command, such as `mise run check:one -- unit`.
3. Fix the code, not the check. If the kind is `infrastructure`, no check failed: run the job again once.

**Done when** the second run passes. If it fails, stop, and post what you know in the issue.

## Repair a flaky test

A flaky test passes and fails on the same commit. Each week, the workflow "Flaky tests" looks for them in the last seven days of CI and keeps one issue about them. The report of CI marks them as known, and the run still fails.

1. See how often it fails, with its exact name: `gh workflow run deflake.yml -f test="NAME" -f runs=50`. The result is in the summary of the run, and the first failing log is in its file `deflake`.
2. Find what changes between two runs, such as the order of two events, a time, or something left from another test. Repair that. Never repeat the test, wait longer, skip it or check less (TST-5).
3. Start the workflow again on your branch with `--ref BRANCH`, and link the run in the pull request.

**Done when** the test passed 50 times out of 50.

## Keep a failing input

A random test that finds a failing case isn't flaky, even if it passes the next time. Correct the code, and keep the case as a test that runs every time.

- **A property (proptest):** the report has a line that starts with `cc`. Commit it in `crates/core/tests/properties.proptest-regressions`. A run on your computer adds it there by itself.
- **The simulation:** the message names the seed. Add a test that calls `simulate` with it in `crates/cloudflare/tests/simulation.rs`.
- **The simulation of the whole pager:** the message names the seed, says what broke, and shows what happened to that alert. `BELLROPE_SEED=N cargo test -p bellrope-cloudflare --test whole_pager one_seed` shows it again, cuts it down to the fewest events, and saves it in `crates/cloudflare/tests/failures/`. Give the file a name that says what broke, and commit it with the correction. It then runs every time. A change to what the simulator asks its random numbers gives seeds and saved failures another meaning. So also write an important case as a test of its own, like `an_earlier_message_never_takes_a_new_text`.
- **The nightly run of the whole pager:** the issue "The simulator found a failing seed" has the shortest run already. Go on as above, on the commit that it names.
- **The fuzz target:** download the input from the run's files. Write its events as a test in `crates/core/src/engine.rs`.

**Done when** the new case failed before the correction, and passes after it.

## Change code that a planted bug is in

`tests/gates/planted.mjs` lists bugs that the simulator of the whole pager must catch (SIM-6). Each names a text in the code, and a test fails when that text is gone.

1. Change `find` and `put`, so that the same bug is planted in the new code.
2. Run `mise run planted -- "TEXT"`, with a part of the bug's name. It takes a few minutes.
3. If the bug can't happen any more, remove it, and say so in the pull request.

**Done when** the bug is caught again. All of them run every night, and the summary of that run shows how many seeds each one needed.

## Review an important change

Do this for the core, contracts, the model, security and the checks themselves. Skip it for typos and routine updates.

1. Start a fresh session. Give it the issue and the diff, and not your own conclusions.
2. Ask for wrong behaviour, differences from the requirement, and security problems, each with an example that shows it.
3. List every finding in the pull request, and how it was settled.

This is a check and not an approval. **Done when** no finding is left without an answer.

## Work on two things at once

1. Give each session its own issue, branch, pull request and folder: `git worktree add ../bellrope-NAME -b fix/NAME origin/main`.
2. Never split work that touches the same files.
3. Remove the folder when its pull request is merged: `git worktree remove ../bellrope-NAME`.

**Done when** each pull request passes on its own.

## Merge stacked pull requests

A stack is a pull request whose base is the branch of another one. The lower one is `fix/A`, and the upper one is `fix/B`.

1. In the description of the upper one, name every protected path that the whole stack changes, also those that come from the lower one. After step 3 they count as its own changes, and the `honesty` check fails without them.
2. The maintainer merges the lower one with a merge commit, and keeps its branch. GitHub closes the upper one if its base is deleted first.
3. Retarget the upper one: `gh pr edit NUMBER --base main`. This alone starts no run of CI.
4. Bring it up to date: `git fetch origin && git switch fix/B && git merge --signoff -m "chore: merge main" origin/main && git push`. This starts the run that counts, and stops an older one.
5. Now delete `fix/A`, and repeat from step 2 with the next one.

Push to one pull request of a stack at a time. A run on an upper one is out of date as soon as the lower one merges.

**Done when** the last one is merged, and `passed` was green for each one after its step 4.

## Land several pull requests together

Only the maintainer does this. The full checks run once for the whole batch, and each pull request keeps its commits and gets its own merge commit.

1. See the plan. This changes nothing: `mise run land -- --batch --dry-run 12 13 14`. It takes 2 to 5 pull requests, and says why it leaves one out.
2. Run it without `--dry-run`. It opens a pull request for the batch, waits for CI, merges it, and writes `Landed in #N` on each original.
3. If the batch fails, it leaves out the pull request that the [report](#repair-ci) points to, or halves the batch. After two failures the rest land one by one.
4. If it stops, for any reason, run the same command again. It goes on from what is on GitHub.

- **These always land alone:** pull requests from outside, more than 300 changed lines, and changes to workflows, dependencies, lockfiles, release files, security settings or the public API. The list of files is `ALONE` in `tools/land.mjs`.
- **When it says that main moved twice:** someone merges at the same time. Wait, and run it again.

**Done when** each original is merged or closed, or the command says why it is still open.

## Clean up each week

1. Look for duplicate code, weak patterns, documents that are no longer true, and rules that never helped.
2. Change one kind of thing in each pull request.

**Done when** the small pull requests are open, or `docs/status.md` says that nothing was needed.
