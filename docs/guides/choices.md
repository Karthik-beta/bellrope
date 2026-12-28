# Choices already made

Follow these without asking. When the maintainer corrects a guess, add the answer here in the same pull request.

| Topic | Choice |
| --- | --- |
| Names | Say what a thing does, in plain words. `return_after_ms`, not `ret`. No abbreviations except `id` and `ms` |
| Time | Milliseconds since 1970 as `u64`, with names that end in `_ms` |
| Errors in the core | None. Every input has an answer, so return a value |
| Errors in the adapter | Return them, so that Cloudflare repeats the event. Never log and carry on |
| Order of storage changes | The timer first, then the alert. When a timer was handled, save the alert first and remove the timer last |
| Logs | One JSON object on each line: `alert_id`, `event`, `step`, `error`, `version`. No personal data |
| Tests | The name is a sentence that states the rule: `a_refused_message_leads_to_the_next_step_at_once` |
| Random tests | A seed decides everything, and a failure prints it |
| Comments | Say why, not what. Cite a code such as ARC-5 when it explains the reason |
| Scripts | Plain `.mjs` files that run on Node.js without a build, with types in comments. `BELLROPE_TYPES=official` checks them with the official compiler |
| Documents | Follow the [style guide](style.md) |
