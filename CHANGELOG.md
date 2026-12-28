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
