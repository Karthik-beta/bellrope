# Architecture

The core decides and the adapter acts. Dependencies point towards the core, so the outside parts can be replaced without changing it.

| Folder | Purpose |
| --- | --- |
| `crates/core/` | Pure Rust with proofs, and no input or output |
| `crates/cloudflare/` | The only crate that touches Cloudflare. Its `pager` module holds the steps, and also runs in memory |
| `spec/` | Quint models: the protocol, and several events at once |
| `tests/agents/` | Tests whether an agent can send an alert with nothing but its guide |
| `tests/gates/` | Deliberately broken examples that every check must reject |
| `tests/skeleton/` | Made-up alerts from end to end, in Cloudflare's local runtime with a pretend Telegram. The demo is here too |
| `fuzz/` | Fuzzing targets, run each night. A workspace of its own, because it needs a nightly compiler |
| `tools/` | Small scripts used by the tasks in `mise.toml` |
| `docs/` | Requirements, status and other documents. Copied to the wiki after each merge |
| `docs/decisions/` | Records of decisions |
| `docs/design/` | The design system: colours, design tokens and rules for later phases. Nothing uses it yet |
| `docs/guides/` | Recipes for common jobs, choices already made and the style guide |
| `LICENSES/` | Licence texts under the names that REUSE expects |
| `.claude/` | Limits and hooks for coding agents |
| `.clusterfuzzlite/` | How CI builds the fuzzing targets |
| `.devcontainer/` | The Linux environment that CI and contributors share |
| `.github/` | CI, labels and templates |

## Rules the checks enforce

- **The core reaches nothing outside itself.** It has no standard library, so it can't read a clock, network, file or environment. Time and random values enter as inputs.
- **The core decides, and never acts.** It takes the saved state and an event, and returns the new state and a list of actions.
- **Only `crates/cloudflare/` may use Cloudflare.** Storage, timers and logging sit behind the `Host` trait. The tests use an in-memory version of it.
- **The core's dependencies are listed** in `tools/architecture.mjs`. Adding one needs approval.
- **No crate may contain unsafe code.**
