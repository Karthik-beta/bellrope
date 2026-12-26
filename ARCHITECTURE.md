# Architecture

The core decides and the adapter acts. Dependencies point towards the core, so the outside parts can be replaced without changing it.

| Folder | Purpose |
| --- | --- |
| `crates/core/` | Pure Rust with proofs, and no input or output |
| `crates/cloudflare/` | The only crate that touches Cloudflare. Added in milestone 3 |
| `spec/` | Quint models of the protocol. Added in milestone 4 |
| `tests/agents/` | Tests whether an agent can use the skeleton. Added in milestone 5 |
| `tests/gates/` | Deliberately broken examples that every check must reject. Added in milestone 5 |
| `tests/skeleton/` | The journey of one fake alert from end to end. Added in milestone 4 |
| `fuzz/` | Fuzzing targets. Added in milestone 4 |
| `tools/` | Small scripts used by the tasks in `mise.toml` |
| `docs/` | Requirements, status and other documents. Copied to the wiki after each merge |
| `docs/decisions/` | Records of decisions. Added in milestone 6 |
| `docs/guides/` | Recipes for common jobs. Added in milestone 5 |
| `.devcontainer/` | The Linux environment that CI and contributors share |
| `.github/` | CI, labels and templates |

`crates/core/` may not depend on `crates/cloudflare/`, on Cloudflare libraries, or on anything that reads a clock, the network or storage. Milestone 3 adds the check that enforces this (ARC).
