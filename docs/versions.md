# Versions

Bellrope will follow [semantic versioning](https://semver.org). Nothing is published yet, and **anything before version 1.0 may change at any time.**

From 1.0, a breaking change needs a new major version. Three things count:

| What | Example of a breaking change |
| --- | --- |
| The library interface | Removing a field from `Decision`, or adding a new kind of `Action` that callers must handle |
| Saved data | Changing how an alert is stored, so that a new version can't read what an old one saved |
| The alert format | Requiring a new field in a request that worked without it |

**Oldest supported Rust version:** the one pinned in `mise.toml`, because Verus needs that exact version. Raising it isn't a breaking change before 1.0. After 1.0, it needs a new minor version.

Old and new versions run side by side for a short time after a deployment. A change to saved data must therefore be readable by both.
