# Failures

What happens when something breaks. This covers the Phase 0 example. Phase 1 has to answer the open questions before it handles a real alert.

| Code | Failure | Expected behaviour | Shown by |
| --- | --- | --- | --- |
| FAIL-1 | The program stops at any moment | An alert that was accepted is still there and still has a timer. An alert that wasn't accepted may be sent again | PROOF-3, `journey.rs`, `simulation.rs`, and a forced restart in `journey.test.ts` |
| FAIL-2 | Cloudflare repeats a timer | The second run changes nothing, and the log says so | PROOF-4, and a repeat after a failure in `journey.test.ts` |
| FAIL-3 | A timer never fires | Cloudflare stops after an alarm has failed seven times. The next request of any kind sets it again. In the example, nothing notices if no request comes. The engine has a second mechanism: a check each minute wakes every alert that is more than a minute late, from a list saved before the alert was accepted. **Open question:** nothing notices if both stop | For the engine, `pager.rs` and `pager.test.ts`, where 99 alerts never get an alarm |
| FAIL-4 | Storage is full or refuses to save | The sender gets an error and not a success, so the alert is known to be unsaved | The order of actions. Not tested against a full store |
| FAIL-5 | Cloudflare is down | The sender gets no answer and must try another way. **Open question:** who tells the person on call? | Nothing yet |
| FAIL-6 | Old and new versions run side by side after a deployment | Both must read what the other saved. In milestone 1, [two of 100 alerts were saved where the new version didn't look](https://github.com/Karthik-beta/bellrope/issues/2#issuecomment-8093737100) | A plan for each change to saved data. Tested on Cloudflare on 27 December 2026: seven alerts met both versions at once, and all were kept |
| FAIL-7 | A new version is bad | One command returns to the previous version: `mise run rollback`. Cloudflare refuses it after a change to the list of Durable Object classes. Then fix the code and deploy again, and keep the old class until no version uses it | Tested on Cloudflare on 27 December 2026: a bad version was rolled back, and every alert could be read |
| FAIL-8 | One alert always fails | It is logged and tried again every ten seconds, and the others go on | `journey.rs`, and `journey.test.ts` in the local runtime |
