# The core

This crate decides, and never acts. Read [ARCHITECTURE.md](../../ARCHITECTURE.md) for the reasons.

- **No outside world.** No clock, network, randomness, environment, or `std`. Time enters inside an `Event`.
- **State and event in, state and actions out.** An action is plain data. The adapter carries out actions in order.
- **No dependency** that isn't listed in `tools/architecture.mjs`.
- **No panics,** unwraps, indexing or plain arithmetic. Use `saturating_add` and `match`.

## Proofs

Code between `verus! {` and `} // verus!` is proven on each run.

- A contract (`requires`, `ensures`) says what callers may rely on. Changing one is a protected change.
- Don't add `requires` to a public function: the adapter isn't proven, so nothing would hold it to that.
- When a proof fails, the code or the contract is wrong. Never use `assume`, `admit`, an axiom or a `verifier` attribute.
- `mise run prove` proves only this crate, in a few seconds.
- `rustfmt` skips this block, so keep its layout by hand.
