import assert from "node:assert/strict";
import { test } from "node:test";
import { dependencyProblems, missingLints, outsideUses } from "./architecture.mjs";
import { CHECKS, groupsFor, tail } from "./check.mjs";
import { problem } from "./commits.mjs";
import { mismatches, pins } from "./doctor.mjs";
import { closingProblems, issueProblems, planProblems } from "./issues.mjs";
import { read } from "./lib.mjs";
import { withoutProofs } from "./mutants.mjs";
import { budgetProblems, shortcuts } from "./proofs.mjs";
import { looseImages, loosePackages, looseVersions, strayLocks, unexplained } from "./rules.mjs";

test("a change runs only the groups it can affect", () => {
  assert.deepEqual(groupsFor(["docs/status.md"]), ["lint"]);
  assert.deepEqual(groupsFor(["crates/core/src/lib.rs"]), [
    "lint",
    "rust",
    "model",
    "journey",
    "mutants",
    "gates",
    "gates-slow",
    "proof",
  ]);
  assert.equal(groupsFor(["tools/check.mjs"]).length, new Set(CHECKS.map((check) => check.group)).size);
});

test("a failure stays within 40 lines", () => {
  assert.equal(tail("x\n".repeat(500)).split("\n").length + 6 <= 40, true);
});

test("commit messages follow the format and credit no AI tool", () => {
  assert.equal(problem("fix: count a repeated timer once"), undefined);
  assert.equal(problem("feat(core)!: change the limit\n\nWhy it changed."), undefined);
  assert.equal(problem("docs: describe how Claude and other agents call the API"), undefined);
  assert.match(problem("Fixed stuff") ?? "", /does not follow/);
  assert.match(problem(`fix: ${"x".repeat(81)}`) ?? "", /does not follow/);
  assert.match(problem("fix: a thing\n\nCo-Authored-By: Claude <noreply@anthropic.com>") ?? "", /credits an AI tool/);
  assert.match(problem("fix: a thing\n\nGenerated with Claude Code") ?? "", /credits an AI tool/);
});

test("version ranges are found", () => {
  assert.equal(
    looseVersions("mise.toml", '[tools]\nnode = "26"\nrust = { version = "latest" }\npnpm = "12.31.0"').length,
    2,
  );
  assert.equal(
    looseVersions(
      "Cargo.toml",
      '[package]\nversion = "0.0.0"\n[dependencies]\na = "1.2.3"\nb = "=1.2.3"\nc = { path = "../c" }',
    ).length,
    1,
  );
  assert.equal(
    loosePackages("package.json", '{"dependencies":{"a":"^1.0.0"},"devDependencies":{"b":"1.2.3"}}').length,
    1,
  );
  assert.equal(looseImages("Dockerfile", "FROM debian:trixie-slim\n").length, 1);
});

test("a lockfile change needs a manifest change", () => {
  assert.equal(strayLocks(["Cargo.lock"]).length, 1);
  assert.equal(strayLocks(["Cargo.lock", "crates/core/Cargo.toml"]).length, 0);
});

test("a folder without a purpose is found", () => {
  assert.equal(unexplained(["fuzz/a", "README.md"], "| `docs/` | x |").length, 1);
});

test("wrong tool versions are named", () => {
  const wanted = pins(read("mise.toml"));
  assert.deepEqual(Object.keys(wanted), [
    "node",
    "rust",
    "verus",
    "typos",
    "zizmor",
    "pnpm",
    "cargo-nextest",
    "cargo-machete",
    "cargo-mutants",
    "wasm-bindgen",
    "binaryen",
    "worker-build",
    "java",
    "apalache",
    "quint",
  ]);
  const installed = { ...wanted, verus: `Version: ${wanted.verus}\nToolchain: ${wanted.rust}-x` };
  const vstd = "0.0.0-2026-12-20-0236";
  assert.deepEqual(mismatches(wanted, installed, vstd), []);
  assert.match(mismatches(wanted, { ...installed, node: "v22.16.0" }, vstd)[0] ?? "", /^node: .*22\.16\.0/);
  assert.match(mismatches(wanted, installed, "0.0.0-2026-12-13-0200")[0] ?? "", /^vstd: .*does not match/);
  assert.match(
    mismatches({ ...wanted, rust: "1.99.0" }, { ...installed, rust: "1.99.0" }, vstd)[0] ?? "",
    /^rust: Verus .* needs/,
  );
});

test("issues and plans need every section and label", () => {
  const labels = /** @type {import("./issues.mjs").Labels} */ (JSON.parse(read(".github/labels.json")));
  const names = ["type: bug", "area: core", "priority: P1"];
  const template = read(".github/ISSUE_TEMPLATE/bug.md");
  const good = template.replace(/^(\*\*.+:\*\*)$/gm, "$1 text");
  assert.deepEqual(issueProblems(good, names, labels), []);
  assert.equal(issueProblems(template, names, labels).length, 3);
  assert.equal(issueProblems(good.replace("### Scope\n", ""), names, labels).length, 1);
  assert.equal(issueProblems(good, ["type: bug", "type: docs", "area: core", "other"], labels).length, 3);
  assert.deepEqual(planProblems("Thanks"), []);
  assert.equal(planProblems("# Implementation plan\n**Approach:** x").length, 3);
  const closed = { state: "closed", state_reason: "completed" };
  assert.equal(closingProblems(closed, ["# Implementation plan"]).length, 1);
  assert.equal(closingProblems(closed, ["# Implementation plan", "## Resolution"]).length, 0);
  assert.equal(closingProblems({ state: "open" }, []).length, 0);
});

test("the core reaches nothing outside itself", () => {
  const bad = ["use std::time::Instant;", "extern crate std;", 'let key = env!("KEY");', "use worker::Date;"];
  for (const line of bad) assert.equal(outsideUses("lib.rs", line).length, 1, line);
  assert.deepEqual(outsideUses("lib.rs", "use alloc::vec::Vec; // not std::vec\nextern crate alloc;"), []);
});

/**
 * @param {string} name
 * @param {string} used
 * @param {string | null} kind
 */
const check = (name, used, kind = null) =>
  dependencyProblems([{ name, manifest_path: "", dependencies: [{ name: used, kind }] }]).length;

test("only listed dependencies are accepted", () => {
  assert.equal(check("bellrope-core", "vstd"), 0);
  assert.equal(check("bellrope-core", "rand"), 1);
  assert.equal(check("bellrope-core", "proptest", "dev"), 0);
  assert.equal(check("bellrope-core", "worker", "dev"), 1);
  assert.equal(check("bellrope-other", "worker"), 1);
  assert.equal(check("bellrope-cloudflare", "worker"), 0);
  assert.equal(missingLints("Cargo.toml", "[package]").length, 1);
});

test("shortcuts in proofs are found", () => {
  const bad = [
    "axiom fn trust_me() ensures false;",
    "uninterp spec fn magic() -> bool;",
    'extern "C" { fn outside(); }',
    "#[verifier::external_body]",
    "assume(false);",
  ];
  for (const line of bad) assert.equal(shortcuts("lib.rs", line).length, 1, line);
  assert.deepEqual(shortcuts("lib.rs", "// assume(false)\nensures next <= limit,"), []);
});

test("a proof over budget and a lost proof are found", () => {
  const cost = { function: "decide", rlimit: 500, "time-micros": 1 };
  const result = {
    "verification-results": { verified: 5, errors: 0 },
    "times-ms": { smt: { "smt-run-module-times": [{ "function-breakdown": [cost] }] } },
  };
  assert.deepEqual(budgetProblems(result, { minimumVerified: 5, solverUnitsPerFunction: 500 }), []);
  assert.equal(budgetProblems(result, { minimumVerified: 6, solverUnitsPerFunction: 499 }).length, 2);
});

test("mutation testing sees the core as ordinary Rust", () => {
  const plain = withoutProofs(read("crates/core/src/lib.rs"));
  assert.match(plain, /pub fn next_count\(count: u32, limit: u32\) -> u32\n\{/);
  assert.doesNotMatch(plain, /verus!|ensures|==>/);
});
