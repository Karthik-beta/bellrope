# Best practices answers

Answers for the passing level of the [OpenSSF Best Practices](https://www.bestpractices.dev/en/criteria/0) programme (BDG-1). The project isn't registered yet, because the maintainer signs up personally. The list of criteria was read on 26 December 2026.

49 are met, 13 don't apply and 5 are not met yet.

| Criterion | Answer | Evidence or reason |
| --- | --- | --- |
| `description_good` | Met | The [README](../README.md) says what Bellrope is and that it isn't usable yet |
| `interact` | Met | The README links to the guide for contributors and the security policy |
| `contribution` | Met | [CONTRIBUTING.md](../CONTRIBUTING.md) |
| `contribution_requirements` | Met | [CONTRIBUTING.md](../CONTRIBUTING.md) lists commit rules, sign-offs and evidence |
| `floss_license` | Met | MIT or Apache 2.0 |
| `floss_license_osi` | Met | Both licences are approved by the Open Source Initiative |
| `license_location` | Met | [LICENSE-MIT](../LICENSE-MIT) and [LICENSE-APACHE](../LICENSE-APACHE) |
| `documentation_basics` | Met | [How to send an alert to the skeleton](guides/skeleton.md), and [recipes](guides/recipes.md) for contributors |
| `documentation_interface` | Met | [The skeleton's requests and answers](guides/skeleton.md) |
| `sites_https` | Met | GitHub serves everything over HTTPS |
| `discussion` | Met | GitHub issues. Discussions wait for the maintainer to turn them on (COM-2) |
| `english` | Met | All documents are in English |
| `maintained` | Met | See the commit history |
| `repo_public` | Met | [The repository](https://github.com/Karthik-beta/bellrope) |
| `repo_track` | Met | Git |
| `repo_interim` | Met | Every change arrives as a pull request with its commits |
| `repo_distributed` | Met | Git |
| `version_unique` | Not yet | Nothing is released |
| `version_semver` | Met | [Version policy](versions.md) |
| `version_tags` | Not yet | Nothing is released |
| `release_notes` | Not yet | Nothing is released. [CHANGELOG.md](../CHANGELOG.md) is ready for it |
| `release_notes_vulns` | Not applicable | Nothing is released |
| `report_process` | Met | Issue forms for bugs and features |
| `report_tracker` | Met | GitHub issues |
| `report_responses` | Not applicable | Nobody has reported a bug yet |
| `enhancement_responses` | Not applicable | Nobody has asked for a feature yet |
| `report_archive` | Met | GitHub issues are public and searchable |
| `vulnerability_report_process` | Met | [SECURITY.md](../SECURITY.md) |
| `vulnerability_report_private` | Met | GitHub's private vulnerability reporting is on |
| `vulnerability_report_response` | Not applicable | No report has arrived yet |
| `build` | Met | `mise run setup`, then `mise run check` |
| `build_common_tools` | Met | Cargo and pnpm |
| `build_floss_tools` | Met | Every tool in [mise.toml](../mise.toml) is open source |
| `test` | Met | Tests for the core, the adapter, the model and the whole journey |
| `test_invocation` | Met | `mise run check` |
| `test_most` | Met | The check fails when less than 80% of the core's lines run (BDG-4) |
| `test_continuous_integration` | Met | CI runs on every pull request |
| `test_policy` | Met | [Recipes](guides/recipes.md): the test comes first |
| `tests_are_added` | Met | The journey test arrived with the skeleton. Mutation tests fail for code that nothing tests |
| `tests_documented_added` | Met | [CONTRIBUTING.md](../CONTRIBUTING.md) asks for the evidence |
| `warnings` | Met | Clippy, Oxlint, a strict type check and zizmor |
| `warnings_fixed` | Met | Any warning fails the check |
| `warnings_strict` | Met | Clippy's pedantic rules are errors |
| `know_secure_design` | Not yet | The maintainer confirms this personally |
| `know_common_errors` | Not yet | The maintainer confirms this personally |
| `crypto_published` | Met | HTTPS only, provided by Cloudflare |
| `crypto_call` | Met | The project contains no cryptography of its own. It compares one secret in constant time |
| `crypto_floss` | Not applicable | Cloudflare provides the encryption |
| `crypto_keylength` | Not applicable | Cloudflare provides the encryption |
| `crypto_working` | Not applicable | Cloudflare provides the encryption |
| `crypto_weaknesses` | Not applicable | Cloudflare provides the encryption |
| `crypto_pfs` | Not applicable | Cloudflare provides the encryption |
| `crypto_password_storage` | Not applicable | No passwords of users are stored |
| `crypto_random` | Not applicable | Nothing generates keys. Whoever deploys chooses the secret |
| `delivery_mitm` | Met | GitHub over HTTPS. Tools are checked against the checksums in [mise.lock](../mise.lock) |
| `delivery_unsigned` | Met | Checksums come from the lockfiles in Git, not from the download's own page |
| `vulnerabilities_fixed_60_days` | Met | CI checks Rust and JavaScript packages against the advisory lists (CI-5) |
| `vulnerabilities_critical_fixed` | Met | The same check fails for any known vulnerability |
| `no_leaked_credentials` | Met | A scan before each commit and in CI, and GitHub's secret scanning (CI-6) |
| `static_analysis` | Met | Clippy, Oxlint, CodeQL and Verus |
| `static_analysis_common_vulnerabilities` | Met | CodeQL with its extended security queries |
| `static_analysis_fixed` | Met | Findings from the linters fail the check. CodeQL's are listed under the repository's Security tab |
| `static_analysis_often` | Met | On every pull request |
| `dynamic_analysis` | Met | Fuzzing each night, property tests and a simulation with crashes |
| `dynamic_analysis_unsafe` | Not applicable | Unsafe Rust is forbidden |
| `dynamic_analysis_enable_assertions` | Met | Fuzzing and tests run with overflow checks and assertions |
| `dynamic_analysis_fixed` | Not applicable | Fuzzing has found nothing so far |
