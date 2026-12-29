# Bellrope

[![CI](https://github.com/Karthik-beta/bellrope/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Karthik-beta/bellrope/actions/workflows/ci.yml)
[![CodeQL](https://github.com/Karthik-beta/bellrope/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/Karthik-beta/bellrope/actions/workflows/codeql.yml)
[![Fuzzing](https://github.com/Karthik-beta/bellrope/actions/workflows/fuzz.yml/badge.svg)](https://github.com/Karthik-beta/bellrope/actions/workflows/fuzz.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/Karthik-beta/bellrope/badge)](https://scorecard.dev/viewer/?uri=github.com/Karthik-beta/bellrope)

Bellrope is an open-source on-call pager. When software breaks, it contacts the right people one after another on Telegram until someone answers, or clearly marks the alert as unanswered.

A pager that loses an alert has failed at its only job. So Bellrope's core is proven, not only tested: for every possible input, it never loses a saved alert, and never contacts anyone after an answer. [What is proven, tested and trusted](PROOFS.md).

**Status: running in a test deployment, before its first release.** Don't rely on it for real alerts yet.

- [1,000 of 1,000 made-up alerts](docs/engine.md#what-1000-alerts-cost) ended correctly on Cloudflare, within the free plan's limits
- [Try it with made-up alerts, on your own computer](docs/guides/demo.md)
- [What is left before the release](docs/status.md)

## Find your way

- [What is being built, and the plan](docs/prd.md)
- [Where the project is going](ROADMAP.md)
- [How to install it, for a test](docs/guides/install.md)
- [How the parts fit together](ARCHITECTURE.md)
- [How to contribute](CONTRIBUTING.md)
- [How to report a security problem](SECURITY.md)

## Licence

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your choice.
