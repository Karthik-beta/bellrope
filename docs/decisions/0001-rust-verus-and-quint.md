# ADR-0001: Rust, Verus and Quint

**Status:** Accepted
**Date:** 26 December 2026
**Governs:** PRF-1 to PRF-9, `crates/core/`, `spec/`

## Context

A pager that loses an alert has failed at its only job. Tests show that some cases work. The rules that matter most must hold in every case, and still run cheaply on Cloudflare.

## Options

1. **Rust with Verus proofs and a Quint model.** One language for the proof and the product. Verus is young and needs one exact Rust version.
2. **Rust with Kani.** Easier to learn, but it checks inputs up to a limit.
3. **TypeScript with tests only.** The fastest to write, with no proofs.

## Decision

Option 1. The core is Rust and proven with Verus. The order of events is modelled in Quint, and steps from the model are replayed against the code.

## Reason

Milestone 1 [showed](https://github.com/Karthik-beta/bellrope/issues/2#issuecomment-8093894780) that proven Rust runs on Cloudflare within the free limits. A proof covers every input, and a model covers every order of events. Neither covers the other's part.

## Consequences

- Rust, Verus and `vstd` are updated together.
- Contributors who change the core have to learn some Verus.
- If Verus stops being maintained, Kani is the fallback. The core is ordinary Rust without it (PRF-8).
