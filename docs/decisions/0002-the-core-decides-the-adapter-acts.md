# ADR-0002: The core decides, the adapter acts

**Status:** Accepted
**Date:** 26 December 2026
**Governs:** ARC-1 to ARC-6, `crates/core/`, `crates/cloudflare/`

## Context

Code that talks to storage, clocks and networks is hard to prove and slow to test. The product also must not depend on one provider more than needed.

## Options

1. **A core that returns decisions as data,** and an adapter that carries them out.
2. **A core that calls interfaces** for storage and time. This is common, but proofs then have to describe every implementation.
3. **One crate** that does both. Less code today, and nothing can be proven or replaced.

## Decision

Option 1. The core takes the saved state and an event, and returns the new state and a list of actions.

## Reason

The same input always gives the same answer, so it can be proven, replayed and tested without waiting. The order of actions is part of the proof, which is what makes a crash safe.

## Consequences

- Storage, timers and logs sit behind the `Host` trait, and tests use a version in memory.
- The adapter is not proven. It stays small, and is tested in Cloudflare's own runtime.
- An action that needs an answer must come back as a new event.
