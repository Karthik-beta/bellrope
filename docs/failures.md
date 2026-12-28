# Failures

What happens when something breaks. An open question has to be answered before Bellrope handles a real alert.

**Decided by the maintainer on 28 December 2026:** if the whole pager stops, the sender has to notice. Nothing outside Bellrope watches it, so a failure while no alert is sent stays unseen until the next one.

| Code | Failure | Expected behaviour | Shown by |
| --- | --- | --- | --- |
| FAIL-1 | The program stops at any moment | An alert that was accepted is still there and still has a timer. An alert that wasn't accepted may be sent again | PROOF-7, `pager.rs`, `simulation.rs`, and a forced restart in `pager.test.ts` |
| FAIL-2 | Cloudflare repeats a timer | The second run changes nothing, except that it removes the timer | PROOF-11, `simulation.rs`, and a repeat after a failure in `pager.test.ts` |
| FAIL-3 | A timer never fires | Cloudflare stops after an alarm has failed seven times. A check each minute wakes every alert that is more than a minute late, from a list saved before the alert was accepted. If both stop, the alert stays open. The sender notices, because it [checks until someone answers](guides/alerts.md#check-until-someone-answers) | `pager.rs`, `simulation.rs`, and `pager.test.ts`, where 99 alerts never get an alarm |
| FAIL-4 | Storage is full or refuses to save | The sender gets an error and not a success, so the alert is known to be unsaved | The order of actions. Not tested against a full store |
| FAIL-5 | Cloudflare is down | The sender gets no answer and must try another way. Bellrope can't tell anyone. The sender notices, because it [checks until someone answers](guides/alerts.md#check-until-someone-answers), and reaches a person another way | The guide only. It can't be tested here |
| FAIL-6 | Old and new versions run side by side after a deployment | Both must read what the other saved. In milestone 1, [two of 100 alerts were saved where the new version didn't look](https://github.com/Karthik-beta/bellrope/issues/2#issuecomment-8093737100) | A plan for each change to saved data. Tested on Cloudflare on 27 December 2026: seven alerts met both versions at once, and all were kept |
| FAIL-7 | A new version is bad | One command returns to the previous version: `mise run rollback`. Cloudflare refuses it after a change to the list of Durable Object classes. Then fix the code and deploy again, and keep the old class until no version uses it | Tested on Cloudflare on 27 December 2026: a bad version was rolled back, and every alert could be read |
| FAIL-8 | One alert always fails | It is logged and tried again after 30 seconds, or sooner if a timer fires before that. The others go on, because each alert has an object of its own | `pager.rs`, and a damaged alert among a hundred in `pager.test.ts` |
| FAIL-9 | Telegram is down, refuses the bot's token, or everyone blocked the bot | Each refusal is in the history, and refused messages are tried again. The last message goes the same way, so it can fail too. The sender can read that the alert is unanswered. The sender notices, because it [checks until someone answers](guides/alerts.md#check-until-someone-answers) | A pretend Telegram that refuses or never answers, in `answers.test.ts` |
| FAIL-10 | The free plan's daily limit runs out | No alert can start or go on until midnight UTC. A sender gets an error. Nobody is told that open alerts have stopped. The sender notices, because it [checks until someone answers](guides/alerts.md#check-until-someone-answers) | The guide only. Not tested with a used-up plan |
