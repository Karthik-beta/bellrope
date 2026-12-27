# ADR-0004: MIT or Apache 2.0

**Status:** Accepted
**Date:** 26 December 2026
**Governs:** `LICENSE-MIT`, `LICENSE-APACHE`, COM-5

## Context

Bellrope should be easy to use, to build on and to contribute to, also inside companies.

## Options

1. **MIT or Apache 2.0, at the user's choice.** The usual choice for Rust.
2. **AGPL.** Hosted versions would have to share their changes. Many companies refuse to use it.
3. **MIT alone.** Shorter, without Apache's patent terms.

## Decision

Option 1.

## Reason

It fits with nearly every other licence, and Apache 2.0 adds a patent grant for those who want it.

## Consequences

- Anyone may sell a hosted Bellrope without giving anything back.
- Contributors keep their copyright, and confirm with a sign-off that they may submit the work.
- Dependencies must have licences that fit with both.
