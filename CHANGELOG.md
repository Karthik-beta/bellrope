# Changelog

Notable changes to Bellrope. Nothing has been released yet.

## Unreleased

- Phase 0 started: requirements, repository layout and licences.
- One check command with pinned tools, run by CI.
- A walking skeleton: a proven core and a Cloudflare Worker that saves one fake alert and counts it once.
- A model of the protocol, replayed against the code, with simulated crashes, fuzzing and mutation tests.
- A broken example for every check.
- Guides, decision records, a threat model and a list of failures.
- Checks for licences, vulnerabilities, secrets, coverage and sign-offs.
- A design system: the palette, design tokens and rules for later phases.
- The Phase 0 example is removed: its counter, storage, `/alerts/` address, `ALERT_SECRET`, model and guide. The engine has a counterpart for each of its checks. Deploying this deletes the example's stored alerts for good.
- The alert engine: a core with proofs, and a tested adapter for Cloudflare. It contacts the people in a plan one after another, can repeat the plan, brings an acknowledged alert back, tells everyone if nobody answers, and deletes an alert 30 days after it ended.
- Senders: each has its own secret and a limit on new alerts. A sender can start, read and resolve an alert.
- A plan file that is checked before it is deployed. An open alert keeps its plan.
- Telegram: messages with buttons to acknowledge or resolve. A person connects with a one-time code, and the owner can list and remove people.
- A check each minute that wakes late alerts, and an optional heartbeat to warn when Bellrope stops.
- A second model, of overlapping events, and a simulator of the whole pager.
- An install guide and a demo.
