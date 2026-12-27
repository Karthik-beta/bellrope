# Threat model

A first list of what could go wrong on purpose. It covers Phase 0: a public repository, one fake alert and no users.

## What is worth protecting

- Alerts: none may be lost, invented or changed.
- The Cloudflare account and its token.
- What people run: the code and the tools that build it.

## Threats

| Code | Threat | What stands in the way | What is left |
| --- | --- | --- | --- |
| THR-1 | Someone sends fake alerts | Each request needs a secret, compared in constant time (SKL-1). A wrong one gets 401 and saves nothing | One secret is shared by all senders, and requests aren't limited. Decide both before real use |
| THR-2 | A secret leaks through the repository, a log or a chat | A scan before each commit and in CI (CI-6), GitHub's own scanning, a test that no log holds the secret, and request logs turned off (SKL-8) | The scan knows common formats only |
| THR-3 | A dependency or tool is malicious | Exact versions, with checksums for all but Rust and `worker-build`, install scripts blocked unless listed (CI-3), a short list for the core (ARC-4), and no secrets in the dev container | New releases are accepted at once until the seven-day wait is on (CI-4) |
| THR-4 | An agent is misled by text in an issue, web page or package | Only the maintainer's messages are instructions. Merging, deploying and reading secrets are denied (AGT-4) | The denials are settings of the agent's own tool. They make a mistake harder, not impossible |
| THR-5 | An agent weakens a check to make it pass | Protected paths must be listed (CHT-1), removed tests need a reason (CHT-2), and each check has a broken example (CHK-6) | Contracts can be too weak from the start. A person has to read them |
| THR-6 | A hostile pull request runs code in CI | CI for pull requests has read-only access and no secrets. zizmor checks the workflows (CI-2) | It can waste CI time |
| THR-7 | The maintainer's GitHub token or the Cloudflare token leaks | Neither is in the repository or the dev container, and the Cloudflare token expires | With the GitHub token, someone can change the rules and merge. With the Cloudflare token, someone can replace or delete the Worker |

## Not covered yet

Real alerts, notification channels, sign-in and many users. Each needs a new look at this page before it is built.
