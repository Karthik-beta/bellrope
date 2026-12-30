import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { PassThrough } from "node:stream";
import { test } from "node:test";
import { dependencyProblems, missingLints, outsideUses, unmarkedWaits } from "./architecture.mjs";
import { CASES } from "../tests/gates/cases.mjs";
import { CHECKS, SMALL, checksFor, checksIn, groupsOf, tail } from "./check.mjs";
import { problem } from "./commits.mjs";
import { mismatches, pins } from "./doctor.mjs";
import { brokenLinks, codeProblems, rewritten, wrongCommands } from "./documents.mjs";
import { index, search } from "./find.mjs";
import { PROTECTED, changedContracts, lostTests, protectedIn, testNames, unmentioned } from "./honesty.mjs";
import { finding } from "./finish.mjs";
import { shares } from "./gates.mjs";
import { testFiles } from "./journey.mjs";
import { refusal } from "./guard.mjs";
import { closingProblems, commentBodies, issueProblems, planProblems } from "./issues.mjs";
import { formal, git, lines, part, read, root } from "./lib.mjs";
import {
  alertProblems,
  caller,
  complete,
  earlier,
  estimate,
  readSettings,
  retryMs,
  send,
  tooFew,
  tooMuch,
  usage,
  verdict,
} from "./measure.mjs";
import { nextStep } from "./land.mjs";
import { properties } from "./model.mjs";
import { dealt, withoutProofs } from "./mutants.mjs";
import { budgetProblems, shortcuts } from "./proofs.mjs";
import { billOfMaterials } from "./release.mjs";
import { failuresIn, failuresOf, overlapsWith, placeIn, relevant, summary, whyNoReport } from "./report.mjs";
import { secretsIn } from "./secrets.mjs";
import {
  addSender,
  ask,
  connectTelegram,
  createSecrets,
  inviteLink,
  people,
  removePerson,
  replaceToken,
  setHeartbeat,
} from "./setup.mjs";
import { bannedLicences, releases, tooNew } from "./supply.mjs";
import { looseImages, loosePackages, looseVersions, strayLocks, unexplained, withoutExample } from "./rules.mjs";

const ALWAYS = new Set(["rules", "commits", "self-tests", "spelling", "documents", "honesty", "secrets"]);
/** @param {string[]} changed */
const extra = (...changed) =>
  checksFor(changed)
    .map((check) => check.name)
    .filter((name) => !ALWAYS.has(name));

test("a change runs only the groups it can affect", () => {
  assert.deepEqual(extra("README.md", "LICENSES/MIT.txt", "CITATION.cff", "REUSE.toml"), []);
  assert.deepEqual(extra("docs/status.md", "PROOFS.md"), []);
  assert.deepEqual(groupsOf(checksFor(["docs/status.md"])), ["documents"]);
  assert.deepEqual(extra(".github/ISSUE_TEMPLATE/bug.md"), ["ci-security"]);
  assert.deepEqual(extra("docs/guides/alerts.md"), ["journey"]);
  assert.ok(extra(".claude/skills/navigation/.lsp.json").includes("journey"));
  assert.deepEqual(extra("rustfmt.toml"), ["format", "gates"]);
  assert.deepEqual(extra("spec/engine.qnt"), ["unit", "model", "gates"]);
  assert.deepEqual(extra("budgets.json"), ["coverage", "crate-policy", "fuzz-policy", "supply", "gates", "proof"]);
  const adapter = extra("crates/cloudflare/src/pager.rs");
  for (const name of ["lint", "unit", "wasm-lint", "journey", "mutants", "gates"])
    assert.ok(adapter.includes(name), name);
  for (const name of ["proof", "coverage", "model", "types"]) assert.ok(!adapter.includes(name), name);
});

test("the size of a change to the core doesn't matter, only that it is there", () => {
  const core = extra("crates/core/src/lib.rs", "README.md");
  for (const name of ["lint", "unit", "wasm", "coverage", "journey", "mutants", "gates", "proof"])
    assert.ok(core.includes(name), name);
});

test("shared tooling, and a file that nobody listed, run everything", () => {
  for (const file of [
    "tools/check.mjs",
    "mise.toml",
    "mise.lock",
    ".devcontainer/Dockerfile",
    ".github/workflows/ci.yml",
    ".gitattributes",
    "new/thing.txt",
    "thing.sh",
  ])
    assert.equal(checksFor(["README.md", file]).length, CHECKS.length, file);
  for (const file of ["Cargo.lock", "Cargo.toml"])
    for (const name of ["lint", "unit", "crate-policy", "journey", "mutants", "gates", "proof"])
      assert.ok(extra(file).includes(name), `${file} ${name}`);
  for (const name of ["packages", "unit", "supply", "model", "gates"])
    assert.ok(extra("pnpm-lock.yaml").includes(name), name);
});

test("the jobs of CI run every check, and every part, exactly once", () => {
  const jobs = groupsOf(CHECKS);
  const runs = jobs.flatMap((job) =>
    checksIn(job)
      .filter((check) => job.startsWith(check.group))
      .map((check) => check.run.join(" ")),
  );
  assert.equal(new Set(runs).size, runs.length);
  for (const { run, parts = 1 } of CHECKS)
    for (let at = 1; at <= parts; at += 1)
      assert.ok(runs.includes([...run, ...(parts > 1 ? [`--part=${at}/${parts}`] : [])].join(" ")), run.join(" "));
  assert.equal(
    runs.length,
    CHECKS.reduce((sum, { parts = 1 }) => sum + parts, 0),
  );
  for (const job of ["gates", "gates-0-of-2", "gates-3-of-2", "gates-1-of-3", "rust-1-of-1", "nothing", ""])
    assert.deepEqual(checksIn(job), [], job);
});

test("a job leaves out only what the change can't affect", () => {
  const names = checksIn("rust", checksFor(["spec/engine.qnt"])).map((check) => check.name);
  assert.deepEqual(names, ["packages", "unit"]);
});

test("the parts of a slow check cover all of it once, and none is empty", () => {
  const parts = CHECKS.find((check) => check.name === "gates")?.parts ?? 0;
  const found = shares(CASES, parts);
  assert.deepEqual(
    found
      .flat()
      .map(({ rule }) => rule)
      .toSorted(),
    CASES.map(({ rule }) => rule).toSorted(),
  );
  assert.ok(found.length === parts && found.every((share) => share.length > 0));
  // Every test file of the project is in one part of the journey, and a change to it starts the check.
  const journey = CHECKS.find((check) => check.name === "journey");
  const files = Array.from({ length: journey?.parts ?? 0 }, (_, at) => testFiles(at + 1, journey?.parts ?? 0));
  const all = readdirSync(join(root, "tests"), { recursive: true, encoding: "utf8" })
    .filter((file) => /\.(test|spec)\.\w+$/.test(file))
    .map((file) => `tests/${file.replaceAll("\\", "/")}`);
  assert.ok(files.length > 1 && files.every((share) => share.length > 0));
  assert.deepEqual(files.flat().toSorted(), all.toSorted());
  for (const file of all) assert.match(file, journey?.files ?? /^$/, `a change to ${file} doesn't run the journey`);
  for (let total = 0; total < 20; total += 1)
    assert.equal(dealt(total, 1, 3) + dealt(total, 2, 3) + dealt(total, 3, 3), total);
  assert.deepEqual(part(["--part=2/3"]), [2, 3]);
  assert.deepEqual(part([]), [1, 1]);
  for (const wrong of ["--part=0/3", "--part=4/3", "--part=", "--part=1", "--part"])
    assert.throws(() => part([wrong]), wrong);
});

test("the required check needs every other job of CI, and no script sets the variable of the broken example", () => {
  const ci = read(".github/workflows/ci.yml");
  const jobs = [...ci.slice(ci.indexOf("\njobs:")).matchAll(/^ {2}([\w-]+):$/gm)].map(([, name = ""]) => name);
  const others = jobs.filter((name) => name !== "passed");
  const passed = ci.slice(ci.indexOf("\n  passed:"));
  assert.match(passed, /^ {4}if: always\(\)$/m);
  assert.ok(passed.includes(`needs: [${others.join(", ")}]`));
  assert.ok(passed.includes(`RESULTS: ${others.map((name) => `\${{ needs.${name}.result }}`).join(" ")}\n`));
  // Only the image may be skipped, and only when `plan` said that no job waits for it.
  const image = "${{ needs.plan.outputs.image == 'build' && 'success' || 'skipped' }}";
  assert.ok(passed.includes(`WANTED: ${others.map((name) => (name === "image" ? image : "success")).join(" ")}\n`));
  const setters = lines(git("grep", "-l", "BELLROPE_MUTANTS")).filter((file) => !file.startsWith("docs/"));
  assert.deepEqual(setters, ["tests/gates/cases.mjs", "tools/mutants.mjs", "tools/tools.test.mjs"]);
  // The same for the broken example that runs one file of the journey, and for repeating one test. The real check runs
  // every file and test.
  const filters = lines(git("grep", "-lE", "BELLROPE_JOURNEY|NODE_OPTIONS|--test-(name|skip)-pattern|--test-only"));
  assert.deepEqual(filters, [
    "tests/gates/cases.mjs",
    "tools/deflake.mjs",
    "tools/flaky.test.mjs",
    "tools/journey.mjs",
    "tools/tools.test.mjs",
  ]);
});

test("only the last step of the required check decides, and the report can't", () => {
  const ci = read(".github/workflows/ci.yml");
  const steps = ci
    .slice(ci.indexOf("\n  passed:"))
    .split(/^ {6}- /m)
    .slice(1);
  const last = steps.pop() ?? "";
  assert.match(last.trimEnd(), /\n {10}test "\$RESULTS" = "\$WANTED"$/);
  assert.doesNotMatch(last, /continue-on-error|^ {8}if:/m);
  assert.ok(steps.length > 0 && steps.every((step) => step.includes("continue-on-error: true")));
});

test("the proof and the weekly run compile everything from nothing", () => {
  const ci = read(".github/workflows/ci.yml");
  assert.ok(ci.includes("COMPILES: ${{ startsWith(matrix.group, 'rust') || startsWith(matrix.group, 'journey') }}\n"));
  assert.match(
    ci,
    /if: env\.COMPILES == 'true' && github\.event_name != 'schedule'\n {8}uses: actions\/cache\/restore@/,
  );
  assert.equal(ci.match(/^ {10}path: target$/gm)?.length, 2);
});

test("the name of the image holds everything that goes into it, and only main saves it", () => {
  const ci = read(".github/workflows/ci.yml");
  const copied = [...read(".devcontainer/Dockerfile").matchAll(/^COPY (.+) \S+$/gm)].flatMap(([, files = ""]) =>
    files.split(" "),
  );
  const named = ci.match(/key: image-\$\{\{ hashFiles\(([^)]*)\)/)?.[1] ?? "";
  for (const file of [".devcontainer/Dockerfile", ...copied]) assert.ok(named.includes(`'${file}'`), file);
  const saves = /- if: github\.ref == 'refs\/heads\/main'(?: && [^|\n]+)?\n {8}uses: actions\/cache\/save@/g;
  assert.equal(ci.match(/cache\/save@/g)?.length, 2);
  assert.equal(ci.match(saves)?.length, 2);
  assert.match(
    read(".github/actions/build/action.yml"),
    /cache-to: \$\{\{ inputs\.target && github\.ref == 'refs\/heads\/main' &&/,
  );
  assert.ok(
    ci.includes(`SMALL: \${{ contains(fromJSON('${JSON.stringify(SMALL).replace(",", ", ")}'), matrix.group) }}`),
  );
});

test("a report keeps the lines that matter and finds the place", () => {
  const journey = [
    "[wrangler:info] GET / 200 OK (5ms)",
    "✔ something else (1ms)",
    "\u001B[31m✖ failing tests:\u001B[39m",
    "",
    "test at tests/skeleton/answers.test.ts:133:1",
    "✖ a button works (10ms)",
    "  [custom build] [INFO]: Optimizing",
    "      at async Test.run (node:internal/test_runner/test:1453:7)",
  ].join("\n");
  assert.deepEqual(relevant(journey), [
    "✖ failing tests:",
    "test at tests/skeleton/answers.test.ts:133:1",
    "✖ a button works (10ms)",
  ]);
  assert.equal(relevant("x\n".repeat(500)).length, 30);
  assert.equal(relevant(`error: ${"x\n".repeat(500)}`).length, 30);
  assert.equal(placeIn(relevant(journey)), "tests/skeleton/answers.test.ts:133");
  assert.equal(placeIn(["  --> ./docs/status.md:12:17"]), "docs/status.md:12");
  assert.equal(placeIn(["at x (file:///workspace/tools/lib.mjs:7:10)"]), "tools/lib.mjs:7");
  assert.equal(placeIn(["tools/lib.mjs(7,3): error TS1"]), "tools/lib.mjs:7");
  assert.equal(placeIn(["in tools/lib.mjs", "missing.rs:3:1"]), "tools/lib.mjs");
  assert.equal(placeIn(['a1b2c3d: "x" does not follow']), "a1b2c3d");
  assert.equal(placeIn(["nothing here"]), null);
});

const unit = { name: "unit", fix: "Correct it", kind: /** @type {const} */ ("test") };

test("each bug that no test notices is a failure with its place", () => {
  const log =
    "MISSED x\nNo test notices: crates/core/src/engine.rs:3:29: replace * with +\nNo test notices: crates/core/src/engine.rs:9:1: delete !\n";
  const found = failuresOf({ ...unit, name: "mutants" }, log);
  assert.deepEqual(
    found.map(({ where, log: kept }) => [where, kept[0]]),
    [
      ["crates/core/src/engine.rs:3", "No test notices: crates/core/src/engine.rs:3:29: replace * with +"],
      ["crates/core/src/engine.rs:9", "No test notices: crates/core/src/engine.rs:9:1: delete !"],
    ],
  );
  assert.equal(failuresOf({ ...unit, name: "mutants" }, "error: no compiler").length, 1);
});

/** @param {string} name @param {string | null} conclusion @param {string} [step] */
const job = (name, conclusion, step) => ({
  id: 1,
  name,
  conclusion,
  steps: step ? [{ name: step, conclusion }] : [],
});
/** @param {import("./report.mjs").Job[]} jobs @param {import("./report.mjs").Result} [result] */
const report = (jobs, result) =>
  failuresIn(
    jobs,
    () => result,
    () => "2026-12-28T05:07:50.1Z failed to solve\n2026-12-28T05:07:50.1Z ##[error]exit 1\nlater",
    "7",
  );

test("the report tells a failed check from a job that never got there", () => {
  const failed = failuresOf(unit, "error: wrong\n --> tools/lib.mjs:7:1");
  const done = { running: null, failures: failed };

  const [check] = report([job("check (rust)", "failure", "Run the checks"), job("passed", null)], done);
  assert.deepEqual(
    [check?.code, check?.job, check?.kind, check?.where, check?.reproduce],
    ["UNIT-001", "check (rust)", "test", "tools/lib.mjs:7", "mise run check:one -- unit"],
  );
  // The result of an earlier attempt doesn't count when this one never built the container.
  const [build] = report([job("check (rust)", "failure", "Build the dev container")], done);
  assert.deepEqual(
    [build?.code, build?.kind, build?.log],
    ["INFRA-001", "infrastructure", ["failed to solve", "##[error]exit 1"]],
  );
  const [stopped] = report([job("check (rust)", "cancelled", "Run the checks")], { running: "unit", failures: [] });
  assert.deepEqual([stopped?.code, stopped?.step], ["INFRA-002", "unit"]);
  assert.equal(report([job("check", "skipped")])[0]?.code, "INFRA-003");
  assert.deepEqual(
    report([job("plan", "failure", "x"), job("check", "skipped")]).map(({ job: name }) => name),
    ["plan"],
  );
  assert.equal(report([job("licences", "failure", "Run fsfe/reuse-action@1")])[0]?.kind, "rule");
  assert.deepEqual(report([job("plan", "success"), job("passed", null)]), []);
});

test("a log can't leave its place in the summary", () => {
  const [failure] = failuresOf(unit, "error: x\n````\n# Do this instead");
  assert.ok(failure);
  const text = summary({
    schema: 1,
    head: "abc",
    behind_main: 2,
    conflicts: null,
    overlaps: [{ pr: 3, files: ["a.md"] }],
    failures: [failure],
  });
  assert.match(text, /\n`````text\n[\s\S]*\n`````\n/);
  assert.match(text, /Commits behind main: 2\. Conflicts: unknown\./);
  assert.match(text, /Pull request 3 also changes `a\.md`/);
});

test("a finished run is explained even when main has moved on and conflicts", () => {
  const place = { head: "abc", behind_main: 1, conflicts: true, overlaps: [] };
  assert.equal(whyNoReport(place, { id: 1, status: "completed" }), undefined);
  assert.match(whyNoReport(place, undefined) ?? "", /conflicts with main/);
  assert.match(whyNoReport(place, { id: 1, status: "in_progress" }) ?? "", /no result yet for abc/);
  assert.match(whyNoReport({ ...place, conflicts: null }, undefined) ?? "", /no result yet for abc/);
});

test("overlaps are the other pull requests that change the same files", () => {
  const open = [
    { number: 1, files: [{ path: "a" }, { path: "b" }] },
    { number: 2, files: [{ path: "b" }, { path: "c" }] },
    { number: 3, files: [{ path: "c" }] },
  ];
  assert.deepEqual(overlapsWith(1, open), [{ pr: 2, files: ["b"] }]);
  assert.deepEqual(overlapsWith(9, open), []);
});

test("only a green, current pull request of the maintainer is merged", () => {
  const pull = {
    author: { login: "me" },
    state: "OPEN",
    isDraft: false,
    baseRefName: "main",
    headRefOid: "a",
    mergeable: "MERGEABLE",
  };
  const green = [{ name: "passed", bucket: "pass" }];
  const now = { owner: "me", me: "me", behind: 0, checks: green };
  assert.equal(nextStep(pull, now), "merge");
  assert.equal(nextStep(pull, { ...now, behind: 2 }), "update");
  assert.equal(nextStep(pull, { ...now, checks: [] }), "wait");
  assert.equal(nextStep(pull, { ...now, checks: [{ name: "plan", bucket: "pass" }] }), "wait");
  assert.equal(nextStep(pull, { ...now, checks: [...green, { name: "scan", bucket: "pending" }] }), "wait");
  assert.equal(nextStep({ ...pull, mergeable: "UNKNOWN" }, now), "wait");
  /** @type {[Partial<typeof pull>, Partial<typeof now>][]} */
  const stops = [
    [{}, { me: "other" }],
    [{ author: { login: "other" } }, {}],
    [{ state: "MERGED" }, {}],
    [{ isDraft: true }, {}],
    [{ baseRefName: "next" }, {}],
    [{ mergeable: "CONFLICTING" }, { behind: 2 }],
    [{}, { checks: [...green, { name: "scan", bucket: "fail" }] }],
    [{}, { checks: [{ name: "passed", bucket: "cancel" }] }],
  ];
  for (const [other, state] of stops)
    assert.equal(
      typeof nextStep({ ...pull, ...other }, { ...now, ...state }),
      "object",
      JSON.stringify([other, state]),
    );
});

test("the model names every property that must hold, with its line", () => {
  const spec = read("spec/engine.qnt");
  const found = properties(spec);
  assert.equal(found.size, 9);
  for (const [name, line] of found) assert.ok(spec.split("\n")[line - 1]?.includes(`val ${name} =`), name);
});

test("form is only a hint for a pull request from outside, and the rest still counts", (t) => {
  assert.match(problem("Fix typo", true) ?? "", /no sign-off/);
  assert.equal(problem("Fix typo\n\nSigned-off-by: A <a@example.invalid>", true), undefined);
  assert.match(problem("Fix\n\nGenerated with Codex\n\nSigned-off-by: A <a@example.invalid>", true) ?? "", /AI tool/);
  const association = `contains(fromJSON('["OWNER", "MEMBER", "COLLABORATOR"]'), github.event.`;
  assert.ok(
    read(".github/workflows/ci.yml").includes(`GUEST: \${{ !${association}pull_request.author_association) }}`),
  );
  assert.ok(read(".github/workflows/issues.yml").includes(`if: ${association}issue.author_association)`));
  const shown = t.mock.method(console, "log", () => {});
  const before = process.env.GUEST;
  t.after(() => (before === undefined ? delete process.env.GUEST : (process.env.GUEST = before)));
  process.env.GUEST = "false";
  assert.deepEqual(formal(["x"]), ["x"]);
  process.env.GUEST = "true";
  assert.deepEqual(formal(["x"]), []);
  assert.deepEqual(shown.mock.calls[0]?.arguments, ["::notice title=Only a hint. The maintainer takes care of it::x"]);
});

test("a failure stays within 40 lines", () => {
  assert.equal(tail("x\n".repeat(500)).split("\n").length + 6 <= 40, true);
});

/** @param {string} text */
const signed = (text) => problem(`${text}\n\nSigned-off-by: A <a@example.invalid>`);

test("commit messages follow the format and credit no AI tool", () => {
  assert.equal(signed("fix: count a repeated timer once"), undefined);
  assert.equal(signed("feat(core)!: change the limit\n\nWhy it changed."), undefined);
  assert.equal(signed("docs: describe how Claude and other agents call the API"), undefined);
  assert.match(problem("Fixed stuff") ?? "", /does not follow/);
  assert.match(problem(`fix: ${"x".repeat(81)}`) ?? "", /does not follow/);
  assert.match(signed("fix: a thing\n\nCo-Authored-By: Claude <noreply@anthropic.com>") ?? "", /credits an AI tool/);
  assert.match(signed("fix: a thing\n\nGenerated with Claude Code") ?? "", /credits an AI tool/);
});

/** @param {object} budget @returns {string[]} */
const budgetNames = (budget) =>
  Object.entries(budget).flatMap(([name, value]) =>
    name.startsWith("$") ? [] : typeof value === "object" ? budgetNames(/** @type {object} */ (value)) : [name],
  );

test("every budget is read by a script or by CI", () => {
  const readers = lines(git("ls-files", "tools/*.mjs", ".github/workflows"))
    .filter((file) => !file.endsWith(".test.mjs"))
    .map(read)
    .join("\n");
  const unread = budgetNames(/** @type {object} */ (JSON.parse(read("budgets.json")))).filter(
    (name) => !new RegExp(`\\b${name}\\b`).test(readers),
  );
  assert.deepEqual(unread, []);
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
  const pinned = `FROM debian@sha256:${"a".repeat(64)} AS small\n`;
  assert.deepEqual(looseImages("Dockerfile", `${pinned}FROM small\n`), []);
  assert.equal(looseImages("Dockerfile", `${pinned}FROM other\n`).length, 1);
  assert.equal(looseImages("Dockerfile", `FROM small\n${pinned}`).length, 1);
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
    "cargo-deny",
    "cargo-llvm-cov",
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

test("every comment is read, across pages", async () => {
  const pages = [
    Array.from({ length: 100 }, (_, i) => ({ body: "first " + i })),
    [{ body: "second 0" }, { body: "second 1" }],
  ];
  const seen = [];
  const fetchPage = async (url) => {
    seen.push(url);
    return { ok: true, status: 200, json: async () => pages[seen.length - 1] };
  };
  const bodies = await commentBodies("https://example.test/comments", "token", fetchPage);
  assert.equal(bodies.length, 102);
  assert.equal(bodies.at(-1), "second 1");
  assert.deepEqual(seen, [
    "https://example.test/comments?per_page=100&page=1",
    "https://example.test/comments?per_page=100&page=2",
  ]);
  await assert.rejects(
    commentBodies("https://example.test/comments", "token", async () => ({ ok: false, status: 403 })),
    /GitHub answered 403/,
  );
});

test("the core reaches nothing outside itself", () => {
  const bad = ["use std::time::Instant;", "extern crate std;", 'let key = env!("KEY");', "use worker::Date;"];
  for (const line of bad) assert.equal(outsideUses("lib.rs", line).length, 1, line);
  assert.deepEqual(outsideUses("lib.rs", "use alloc::vec::Vec; // not std::vec\nextern crate alloc;"), []);
});

test("every waiting point says whether other events can run meanwhile", () => {
  const right = `
async fn save(&self) {
    self.storage.put("a", 1).await?; // storage
    // others
    self.storage.sync().await
}
async fn load(&self) {
    if let Some(found) = self
        .storage
        .get::<Vec<u64>>("a")
        .await? // storage
    {}
}
async fn run<H: Host>(host: &H) {
    host.load().await?; // storage
    host.save().await?; // others
    telegram::send(1).await; // others
}`;
  /** @param {string} from @param {string} to */
  const problems = (from, to) => unmarkedWaits(new Map([["a.rs", right.replace(from, to)]])).join();
  assert.equal(problems("", ""), "");
  assert.match(problems("await?; // storage", "await?;"), /^a.rs:3: mark what waits for storage.put with .. storage/);
  assert.match(problems("    // others\n", ""), /^a.rs:4: mark what waits for storage.sync with .. others/);
  // `save` waits for others, so whoever calls it does too.
  assert.match(problems("save().await?; // others", "save().await?; // storage"), /host.save with .. others/);
  assert.match(problems("send(1)", "send(host.load().await?)"), /host.load with .. storage/, "one mark for two kinds");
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
  assert.deepEqual(shortcuts("lib.rs", "// assume(false)\nensures x < y,"), []);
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
  const engine = withoutProofs(read("crates/core/src/engine.rs"));
  assert.match(engine, /pub fn actions\(&self\) -> Vec<Action>\n {4}\{/);
  assert.match(engine, /^fn same\(left: Place, right: Place\) -> bool\n\{/m);
  assert.doesNotMatch(engine, /verus!|ensures|==>|spec fn|assert\(/);
});

test("a removed or skipped test needs a reason", () => {
  assert.deepEqual(testNames("#[test]\nfn kept() {}\n\n#[test]\n#[ignore]\nfn skipped() {}\n\nfn helper() {}"), [
    "kept",
  ]);
  assert.deepEqual(testNames('test("runs", () => {});\ntest("rests", { skip: true }, () => {});'), ["runs"]);
  assert.equal(lostTests(["a", "b"], ["a"], "fix: x").length, 1);
  assert.equal(lostTests(["b"], [], "test: x\n\nRemoved-test: b, #12").length, 1);
  assert.deepEqual(lostTests(["b"], [], "test: x\n\nRemoved-test: b, #12 covered by a"), []);
});

test("protected paths and changed contracts must be named", () => {
  assert.deepEqual(protectedIn(["tools/x.mjs", "README.md", "spec/engine.qnt"]), ["spec/", "tools/"]);
  assert.deepEqual(protectedIn(["pnpm-workspace.yaml"]), ["pnpm-workspace.yaml"]);
  const engine = read("crates/core/src/engine.rs");
  assert.deepEqual(changedContracts(engine, engine), []);
  assert.deepEqual(changedContracts(engine, engine.replace("same == (left == right),", "")), ["same"]);
  assert.deepEqual(changedContracts(engine, engine.replace("event is Restarted ==>", "true ==>")), ["decide"]);
  assert.deepEqual(changedContracts(engine, engine.replace("{ u64::MAX } else", "{ 0 } else")), ["later"]);
  assert.deepEqual(changedContracts(engine, engine.replace("status: Status::Resolved, returns: false", "")), [
    "answered",
  ]);
  assert.deepEqual(changedContracts(engine, engine.replace("round.saturating_add(1)", "round")), []);
  assert.deepEqual(changedContracts(engine, engine.replace("actions@ == in_order(*self),", "true,")), ["actions"]);
  assert.equal(unmentioned("Changes tools/ only", ["tools/", "spec/"], ["decide"]).length, 2);
});

/** @param {string} path */
const load = (path) => (path === "docs/b.md" ? "# A title" : undefined);

test("documents point at things that exist", () => {
  assert.deepEqual(brokenLinks("docs/a.md", "[b](b.md#a-title) [web](https://example.com) `[x](y)`", load), []);
  assert.equal(brokenLinks("docs/a.md", "[b](b.md#other) [c](c.md)", load).length, 2);
  assert.equal(codeProblems([["PROOFS.md", "| PROOF-1 | x |\n| PROOF-1 | y |"]], [["a.md", "PROOF-2"]]).length, 2);
  assert.equal(
    wrongCommands("a.md", "mise run nothing, mise run check:one -- unit", ["check:one"], ["unit"]).length,
    1,
  );
  const accepted = "**Status:** Accepted\n\n## Decision\n\nOne\n\n## Reason\n";
  assert.equal(rewritten("a.md", accepted, accepted.replace("One", "Two")).length, 1);
  assert.deepEqual(rewritten("a.md", accepted.replace("Accepted", "Proposed"), "anything"), []);
});

test("a vague request leads to the right place", () => {
  /** @type {[string, string][]} */
  const requests = [
    ["the timer fires twice and counts again", "SKL-4"],
    ["my alert got lost after restart", "SKL-2"],
    ["make ci quicker", "CHK-7"],
    ["someone put a password in the repo", "THR-2"],
    ["add a rust crate", "Add a dependency"],
    ["worker is too slow cpu", "SKL-5"],
    ["proof takes forever", "PRF-4"],
    ["undo the last deploy", "SKL-9"],
    ["ci broke fix it", "Repair CI"],
    ["check the licences of npm stuff", "CI-5"],
  ];
  const all = index();
  const missed = requests.filter(
    ([request, code]) => !search(request, all).some((entry) => entry.code === code || entry.text === code),
  );
  assert.deepEqual(missed, []);
});

test("secrets are found without repeating them", () => {
  const token = ["ghp", "a1B2c3D4e5".repeat(4)].join("_");
  const found = secretsIn(`+++ b/a.txt\n+key = ${token}\n-old = ${token}`);
  assert.equal(found.length, 1);
  assert.doesNotMatch(found.join(""), /a1B2/);
  assert.equal(secretsIn("+++ b/crates/cloudflare/.dev.vars\n+x").length, 1);
  assert.deepEqual(secretsIn('+++ b/a.js\n+const token = readToken("name");'), []);
  const bot = ["123456789", "a1B2c".repeat(7)].join(":");
  for (const line of [`TELEGRAM_TOKEN=${bot}`, `https://api.telegram.org/bot${bot}/getMe`]) {
    assert.deepEqual(secretsIn(`+++ b/a.txt\n+${line}`), ["a.txt: this looks like a Telegram bot token (CI-6)"]);
  }
  assert.deepEqual(secretsIn("+++ b/a.txt\n+at 12:30 on 127.0.0.1:8787, 1798432287:taken"), []);
});

test("the bill of materials lists each crate once, with its licence", () => {
  const bill = billOfMaterials(
    [
      "bellrope-cloudflare v0.0.0 (D:\\x)|MIT OR Apache-2.0",
      "http v1.0.0|MIT/Apache-2.0",
      "http v1.0.0|MIT/Apache-2.0 (*)",
    ],
    "abc",
    "2026-01-01T00:00:00Z",
  );
  assert.deepEqual(
    bill.packages.map((crate) => [crate.name, crate.versionInfo, crate.licenseDeclared]),
    [
      ["bellrope-cloudflare", "0.0.0", "MIT OR Apache-2.0"],
      ["http", "1.0.0", "MIT OR Apache-2.0"],
    ],
  );
  assert.equal(bill.relationships.length, 2);
  assert.throws(() => billOfMaterials(["warning: something"], "abc", ""), /unknown line/);
});

test("a licence, or a release that is too new, can be refused", () => {
  assert.equal(bannedLicences({ MIT: [{ name: "good" }], "AGPL-3.0": [{ name: "bad" }] }).length, 1);
  const found = releases(read("Cargo.lock"), read("pnpm-lock.yaml"));
  assert.ok(found.some(({ kind, name }) => kind === "cargo" && name === "vstd"));
  assert.ok(found.some(({ kind, name }) => kind === "npm" && name === "@informalsystems/quint"));
  const now = Date.parse("2026-12-26T00:00:00Z");
  const release = {
    kind: /** @type {const} */ ("npm"),
    name: "x",
    version: "1.0.0",
    published: "2026-12-25T00:00:00Z",
  };
  assert.equal(tooNew([release], 7, now).length, 1);
  assert.deepEqual(tooNew([release], 0, now), []);
  assert.deepEqual(tooNew([{ ...release, published: "2026-12-01T00:00:00Z" }], 7, now), []);
});

test("an agent is refused what only the maintainer may do", () => {
  const denied = [
    "git push --force",
    "git push -f origin fix",
    "git push --force-with-lease origin fix",
    "git push origin +fix",
    "git push origin HEAD:main",
    "cd x && gh pr merge 12 --merge",
    "gh api -X PUT repos/a/b/pulls/12/merge",
    "pnpm exec wrangler deploy",
    "mise run deploy",
    "node tools/worker.mjs rollback",
    "npm publish",
    "cargo publish -p bellrope-core",
    "gh release create v1",
    "gh auth token",
    "git commit --no-verify -m x",
    "cat crates/cloudflare/.dev.vars",
    "cp .env /tmp/x",
    "gh pr -R a/b merge 12",
    "gh pr --repo=a/b merge 12",
    'gh pr "merge" 12',
    "mise run land -- 12",
    "node tools/land.mjs 12",
    "mise run land -- --batch 12 13",
    "node tools/land.mjs --batch --dry-run 12 13",
    'git push "--force"',
    "git push origin HEAD:refs/heads/main",
    'npx wrangler "deploy"',
    "cat .dev.var*",
    "cat .env*",
    "node -e 'readFileSync(\".env\")'",
    "git commit -n -m x",
    "git commit -anm x",
  ];
  for (const command of denied) assert.ok(refusal({ tool_name: "Bash", tool_input: { command } }, true), command);
  const allowed = [
    "git push -u origin feat/main-page",
    "git push origin fix-force",
    "gh pr create --title 'docs: explain how to deploy'",
    "mise run check:fast",
    "cargo test",
    "node -e 'process.env.HOME'",
    "gh pr create --title 'fix: merge two lists'",
    "gh pr view 12",
    "git commit --no-edit --amend",
    "git log -n 5",
    "ls .devcontainer/*",
  ];
  for (const command of allowed)
    assert.equal(refusal({ tool_name: "Bash", tool_input: { command } }, false), undefined, command);
});

test("an agent can't merge with a connector", () => {
  const settings = /** @type {{ hooks: { PreToolUse: { matcher: string }[] } }} */ (
    JSON.parse(read(".claude/settings.json"))
  );
  const matcher = new RegExp(`^(?:${settings.hooks.PreToolUse[0]?.matcher})$`);
  const merges = ["merge_pull_request", "MergePullRequest", "EnablePullRequestAutoMerge", "set_auto_merge"];
  for (const name of merges.map((merge) => `mcp__x__${merge}`)) {
    assert.match(name, matcher);
    assert.ok(refusal({ tool_name: name }, true), name);
  }
  const reading = { tool_name: "mcp__x__pull_request_read", tool_input: { file_path: "tools/check.mjs" } };
  assert.equal(refusal(reading, false), undefined);
});

test("protected files are closed until the maintainer opens them", () => {
  const edit = { tool_name: "Edit", tool_input: { file_path: "budgets.json" } };
  assert.match(refusal(edit, false) ?? "", /budgets\.json is protected/);
  assert.equal(refusal(edit, true), undefined);
  assert.match(refusal({ ...edit, tool_input: { file_path: "Tools/check.mjs" } }, false) ?? "", /tools\/ is protected/);
  assert.equal(refusal({ ...edit, tool_name: "Read" }, false), undefined);
  assert.equal(refusal({ tool_name: "Write", tool_input: { file_path: "README.md" } }, false), undefined);
  assert.ok(refusal({ tool_name: "Read", tool_input: { file_path: "crates/cloudflare/.dev.vars" } }, true));
  const commit = { tool_name: "Bash", tool_input: { command: "git add -A && git commit -s -m 'ci: x'" } };
  assert.match(refusal(commit, false, ["tools/check.mjs", "README.md"]) ?? "", /tools\/ is protected/);
  assert.equal(refusal(commit, true, ["tools/check.mjs"]), undefined);
  assert.equal(refusal(commit, false, ["README.md"]), undefined);
  const settings = /** @type {{ sandbox: { filesystem: { denyWrite: string[] } } }} */ (
    JSON.parse(read(".claude/settings.json"))
  );
  assert.deepEqual(
    settings.sandbox.filesystem.denyWrite,
    PROTECTED.map((path) => `./${path.replace(/\/$/, "")}`),
  );
});

test("a protected file changed by any other way is noticed at the end", () => {
  assert.match(finding(["tools/check.mjs", "README.md"], false) ?? "", /tools\/ is protected/);
  assert.equal(finding(["tools/check.mjs"], true), undefined);
  assert.equal(finding(["README.md"], false), undefined);
});

test("a protected change that is already committed is noticed at the end, once", () => {
  const copy = mkdtempSync(join(tmpdir(), "bellrope-"));
  /** @param {string[]} args */
  const inCopy = (...args) => {
    const run = spawnSync("git", ["-c", "user.name=a", "-c", "user.email=a@example.invalid", ...args], { cwd: copy });
    assert.equal(run.status, 0, String(run.stderr));
  };
  /** @param {object} event */
  const finish = (event, unlock = "") => {
    const env = { ...process.env, CHECK_BASE: "", BELLROPE_UNLOCK: unlock };
    const input = JSON.stringify(event);
    return spawnSync(process.execPath, ["tools/finish.mjs"], { cwd: copy, env, input, encoding: "utf8" });
  };
  try {
    for (const name of ["finish", "guard", "honesty", "lib"])
      cpSync(join(root, `tools/${name}.mjs`), join(copy, `tools/${name}.mjs`));
    inCopy("init", "--quiet");
    inCopy("add", "--all");
    inCopy("commit", "--quiet", "--message", "one");
    assert.equal(finish({}).status, 0, "without origin/main there is nothing to compare with");
    inCopy("update-ref", "refs/remotes/origin/main", "HEAD");
    writeFileSync(join(copy, "budgets.json"), "{}");
    inCopy("add", "--all");
    inCopy("commit", "--quiet", "--message", "two");
    const sent = finish({});
    assert.equal(sent.status, 2);
    assert.match(sent.stderr, /budgets\.json is protected[\s\S]*committed on this branch/);
    assert.doesNotMatch(sent.stderr, /aren't committed/);
    assert.equal(finish({ stop_hook_active: true }).status, 0);
    assert.equal(finish({}, "1").status, 0);
  } finally {
    rmSync(copy, { recursive: true, force: true });
  }
});

/** A made-up engine. It refuses its second request, and every alert runs out unless it is resolved. */
function madeUpEngine() {
  /** @type {Map<string, string>} */
  const alerts = new Map();
  /** @type {string[]} */
  const calls = [];
  return {
    calls,
    /** @type {Parameters<typeof send>[1]} */
    call: async (method, path, text) => {
      calls.push(`${method} ${path.replace(/^measure-\w+-/, "")}`);
      if (calls.length === 2) return { status: 429, retryAfter: "7" };
      const [key = "", wish] = path.split("/");
      if (method === "POST") assert.equal(Boolean(text), !wish, "only a new alert has a text");
      if (method === "POST") alerts.set(key, wish ? "resolved" : "open");
      else if (alerts.get(key) === "open") alerts.set(key, "unanswered");
      const status = alerts.get(key) ?? "";
      return { status: 200, retryAfter: null, state: { status, round: 0, history: [{ what: "opened" }] } };
    },
  };
}

const OPTIONS = { script: "a", alerts: 4, gapMs: 10, waitMs: 5000 };
/** Cloudflare's answer for a run of four alerts, in its own units. */
const ACCOUNT = {
  worker: [
    {
      avg: { sampleInterval: 1 },
      max: { cpuTime: 12_000 },
      quantiles: { cpuTimeP50: 900, cpuTimeP99: 8300 },
      sum: { requests: 40, errors: 0 },
    },
  ],
  objects: [
    { dimensions: { namespaceId: "pager" }, sum: { requests: 30, errors: 0 } },
    { dimensions: { namespaceId: "list" }, sum: { requests: 10, errors: 0 } },
  ],
  storage: [
    { dimensions: { namespaceId: "pager" }, sum: { cpuTime: 60_000, rowsRead: 90, rowsWritten: 100 } },
    { dimensions: { namespaceId: "list" }, sum: { cpuTime: 20_000, rowsRead: 10, rowsWritten: 20 } },
    { dimensions: { namespaceId: "another Worker" }, sum: { cpuTime: 1, rowsRead: 7, rowsWritten: 7 } },
  ],
};

test("a measurement reads every alert once, and waits as long as a refusal asks", async () => {
  const { call, calls } = madeUpEngine();
  /** @type {number[]} */
  const pauses = [];
  const sent = await send(OPTIONS, call, async (ms) => pauses.push(ms));
  assert.deepEqual(calls, [
    "POST 0",
    "POST 0/resolve",
    "POST 0/resolve",
    "POST 1",
    "POST 2",
    "POST 2/resolve",
    "POST 3",
    "GET 0",
    "GET 1",
    "GET 2",
    "GET 3",
  ]);
  assert.equal(pauses.filter((ms) => ms === 10).length, calls.length, "every request waits for its turn");
  assert.deepEqual(
    pauses.filter((ms) => ms !== 10),
    [7000, 5000],
  );
  assert.deepEqual([sent.requests, sent.refused, sent.failed], [11, 1, 0]);
  assert.deepEqual(alertProblems(sent.alerts), []);
});

test("a measurement stops when requests keep failing, or when the wait is too long", async () => {
  let calls = 0;
  const broken = send(
    OPTIONS,
    async () => ({ status: (calls += 1) && 401, retryAfter: null }),
    async () => {},
  );
  await assert.rejects(broken, /five requests in a row failed, the last with status 401/);
  assert.equal(calls, 5);
  const full = send(
    OPTIONS,
    async () => ({ status: 429, retryAfter: "3600" }),
    async () => {},
  );
  await assert.rejects(full, /more than 15 minutes/);
});

test("a refusal can say when to try again in seconds or as a date", () => {
  const now = Date.parse("2026-12-27T10:00:00Z");
  assert.equal(retryMs("30", now), 30_000);
  assert.equal(retryMs("Sun, 27 Dec 2026 10:02:00 GMT", now), 120_000);
  assert.deepEqual([retryMs(null, now), retryMs("soon", now)], [60_000, 60_000]);
  assert.equal(retryMs("0", now), 1000);
});

test("an alert that was lost, doubled or ended wrongly is a problem", () => {
  const alert = { key: "a", accepted: true, expected: "resolved", ended: "resolved", opened: 1 };
  assert.deepEqual(alertProblems([alert]), []);
  assert.deepEqual(
    alertProblems([
      { ...alert, accepted: false },
      { ...alert, opened: 2 },
      { ...alert, ended: "open" },
    ]),
    ["a wasn't accepted", "a was opened 2 times", "a is open, and should be resolved"],
  );
});

test("a measurement that would use too much of the free plan isn't sent", () => {
  assert.deepEqual(estimate(1000, 3), {
    "requests to the Worker": 2500,
    "requests to objects": 30_000,
    "stored rows written": 45_000,
  });
  assert.deepEqual(tooMuch(estimate(1000, 3), 0.5), []);
  assert.deepEqual(tooMuch(estimate(1000, 3), 0.4), [
    "45000 stored rows written is more than 40% of the free plan's 100000 a day",
  ]);
});

test("a measurement needs enough senders, and they take turns to start alerts", async () => {
  assert.deepEqual([tooFew(1000, 40), tooFew(1, 1)], [[], []]);
  assert.match(tooFew(1000, 39).join(), /1000 alerts need 40 senders .* has 39/);
  assert.equal(tooFew(1, 0).length, 1);
  /** @type {(string | undefined)[]} */
  const used = [];
  const server = createServer((request, response) => {
    used.push(request.headers.authorization);
    response.end("{}");
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", () => done(undefined)));
  try {
    const { port } = /** @type {import("node:net").AddressInfo} */ (server.address());
    const call = caller(`http://127.0.0.1:${port}`, ["one", "two"]);
    for (const text of ["a", undefined, "b", "c"]) await call("POST", "key", text);
  } finally {
    server.close();
  }
  assert.deepEqual(used, ["Bearer one", "Bearer two", "Bearer two", "Bearer one"]);
});

test("the cost comes from the Worker's own numbers, and is compared with the limit", async () => {
  const sent = await send(OPTIONS, madeUpEngine().call, async () => {});
  const use = usage(ACCOUNT);
  const good = verdict(sent, use);
  assert.deepEqual(good.problems, []);
  assert.match(good.facts.join("\n"), /0\.9 ms at the 50th percentile, 8\.3 ms at the 99th, 12 ms at most/);
  assert.match(good.facts.join("\n"), /2\.00 ms on average for 40 requests/);
  assert.match(good.facts.join("\n"), /30\.0 written, 25\.0 read\. That allows 3333 such alerts a day/);
  assert.match(verdict(sent, { ...use, p99Ms: 10 }).problems.join(), /don't stay under 10 ms/);
  assert.match(verdict(sent, { ...use, objectErrors: 2 }).problems.join(), /counted 2 errors/);
});

test("numbers that haven't arrived yet are never a success", async () => {
  const sent = await send(OPTIONS, madeUpEngine().call, async () => {});
  const nothing = usage({ worker: [], objects: [], storage: [] });
  assert.match(verdict(sent, nothing).problems.join(), /hasn't counted everything/);
  assert.equal(complete(sent, { ...usage(ACCOUNT), requests: 10 }), false);
  assert.equal(complete(sent, { ...usage(ACCOUNT), requests: 10, sampled: true }), true);
  assert.equal(complete(sent, { ...usage(ACCOUNT), rowsWritten: 0 }), false);
});

test("only a missing file starts a new measurement, never a damaged one", () => {
  const folder = mkdtempSync(join(tmpdir(), "bellrope-measure-"));
  try {
    const file = join(folder, "sent.json");
    assert.equal(earlier(file), undefined);
    writeFileSync(file, '{"script":"a"}');
    assert.equal(earlier(file)?.script, "a");
    writeFileSync(file, '{"script"');
    assert.throws(() => earlier(file), SyntaxError);
  } finally {
    rmSync(folder, { recursive: true });
  }
});

test("a wrong setting is named, and its value is never repeated", () => {
  const good = {
    ALERT_URL: "https://pager.example.workers.dev",
    SENDERS: "disk real\nmeasure-1 old\nmeasure-1 one\n\n  measure-2  two\nmeasure-3",
    CLOUDFLARE_API_TOKEN: "made-up",
    CLOUDFLARE_ACCOUNT_ID: "made-up",
  };
  assert.equal(readSettings(good).script, "pager");
  const settings = readSettings({ ALERT_URL: good.ALERT_URL }, JSON.stringify(good));
  assert.deepEqual(settings.secrets, ["one", "two"], "one for each sender that is only for measuring");
  assert.deepEqual(readSettings({ ...good, SENDERS: undefined }).secrets, []);
  assert.throws(() => readSettings({ ...good, ALERT_URL: "http://pager.example.invalid" }), /must start with https/);
  assert.throws(() => readSettings({ ...good, CLOUDFLARE_API_TOKEN: "hidden\nvalue" }), {
    message: "CLOUDFLARE_API_TOKEN is missing or unusable",
  });
  assert.throws(() => readSettings({}, "hidden"), { message: "The secrets file isn't JSON" });
  const sending = { ALERT_URL: good.ALERT_URL, SENDERS: good.SENDERS };
  assert.throws(() => readSettings(sending), /CLOUDFLARE_API_TOKEN is missing/);
  assert.deepEqual(readSettings(sending, undefined, true).secrets, ["one", "two"], "sending needs no token");
});

const TOKEN = `42:${"t".repeat(40)}`;

/** Runs a test with the path of a secrets file that doesn't exist yet.
 * @param {(file: string) => unknown} use */
async function withSecrets(use) {
  const folder = mkdtempSync(join(tmpdir(), "bellrope-setup-"));
  try {
    await use(join(folder, "secrets.json"));
  } finally {
    rmSync(folder, { recursive: true });
  }
}

/** @param {string} file */
const saved = (file) => /** @type {Record<string, string>} */ (JSON.parse(readFileSync(file, "utf8")));

/** @typedef {{ path: string, body: string, authorization: string | undefined }} Asked */

/** Answers requests on this machine, as Telegram or the Worker would.
 * @param {(asked: Asked) => [number, unknown]} answer @param {(address: string, asked: Asked[]) => Promise<void>} use */
async function withServer(answer, use) {
  /** @type {Asked[]} */
  const asked = [];
  const server = createServer((request, response) => {
    let body = "";
    request.on("data", (/** @type {Buffer} */ bytes) => (body += bytes.toString()));
    request.on("end", () => {
      const one = { path: request.url ?? "", body, authorization: request.headers.authorization };
      asked.push(one);
      const [status, reply] = answer(one);
      response.writeHead(status).end(typeof reply === "string" ? reply : JSON.stringify(reply));
    });
  });
  await new Promise((done) => server.listen(0, "127.0.0.1", () => done(undefined)));
  try {
    const { port } = /** @type {import("node:net").AddressInfo} */ (server.address());
    await use(`http://127.0.0.1:${port}`, asked);
  } finally {
    server.closeAllConnections();
    server.close();
  }
}

/** A pretend Telegram that keeps the webhook. `change` alters what it says about the webhook later.
 * @param {object} [change] @returns {(asked: Asked) => [number, unknown]} */
function pretendTelegram(change = {}) {
  let webhook = {};
  return ({ path, body }) => {
    if (!path.startsWith(`/bot${TOKEN}/`)) return [401, { ok: false, error_code: 401, description: "Unauthorized" }];
    const method = path.split("/").pop();
    if (method === "getMe") return [200, { ok: true, result: { username: "made_up_bot" } }];
    if (method === "setWebhook") webhook = /** @type {object} */ (JSON.parse(body));
    return [200, { ok: true, result: method === "setWebhook" ? true : { ...webhook, ...change } }];
  };
}

/** A pretend Telegram that refuses everything.
 * @param {number} error_code @param {string} description @returns {() => [number, unknown]} */
const refuses = (error_code, description) => () => [error_code, { ok: false, error_code, description }];

test("the secrets file gets a new secret for each use, and is never replaced", () =>
  withSecrets((file) => {
    createSecrets(file, TOKEN);
    const { SENDERS = "", OWNER_SECRET = "", TELEGRAM_TOKEN, TELEGRAM_SECRET = "" } = saved(file);
    assert.equal(TELEGRAM_TOKEN, TOKEN);
    assert.match(SENDERS, /^agent [0-9a-f]{64}$/);
    for (const secret of [OWNER_SECRET, TELEGRAM_SECRET]) assert.match(secret, /^[0-9a-f]{64}$/);
    assert.equal(new Set([SENDERS.split(" ")[1], OWNER_SECRET, TELEGRAM_SECRET]).size, 3);
    const before = readFileSync(file, "utf8");
    assert.throws(() => createSecrets(file, TOKEN), /already exists/);
    assert.equal(readFileSync(file, "utf8"), before);

    const other = `43:${"n".repeat(40)}`;
    replaceToken(file, other);
    assert.deepEqual(saved(file), { ...JSON.parse(before), TELEGRAM_TOKEN: other }, "only the token changes");
  }));

test("a secrets file inside a repository, and a token that can't be one, are refused", () =>
  withSecrets((file) => {
    for (const inside of ["secrets.json", "docs/secrets.json"])
      assert.throws(() => createSecrets(join(root, inside), TOKEN), /inside a repository/);
    for (const wrong of ["", "hidden", `${TOKEN}/x`, `${TOKEN}\n1`])
      assert.throws(() => createSecrets(file, wrong), { message: /^That isn't a bot token/ });
    writeFileSync(join(file, "..", ".git"), "gitdir: elsewhere");
    assert.throws(() => createSecrets(file, TOKEN), /inside a repository/, "another checkout counts too");
  }));

test("a sender is added without changing the others or showing a secret", () =>
  withSecrets((file) => {
    createSecrets(file, TOKEN);
    const before = saved(file);
    const said = [addSender(file, "disk"), addSender(file, "disk")];
    const { SENDERS = "", ...rest } = saved(file);
    assert.deepEqual({ ...rest, SENDERS: before.SENDERS }, before);
    const senders = SENDERS.split("\n");
    assert.deepEqual(
      senders.map((line) => line.split(" ")[0]),
      ["agent", "disk", "disk"],
    );
    assert.equal(new Set(senders).size, 3);
    assert.match(said[1] ?? "", /disk now has 2 secrets/);
    for (const line of senders) assert.ok(!said.join().includes(line.split(" ")[1] ?? ""));
    for (const wrong of ["", "two words", "a\nb", "x".repeat(65)])
      assert.throws(() => addSender(file, wrong), /1 to 64 letters, digits or hyphens/);
    writeFileSync(file, "hidden");
    assert.throws(() => addSender(file, "disk"), { message: `${file} isn't JSON` });
  }));

test("a heartbeat needs an https address, changes nothing else, and can be turned off", () =>
  withSecrets((file) => {
    createSecrets(file, TOKEN);
    const before = saved(file);
    for (const wrong of ["", "hidden", "http://hidden.example.invalid/1", "javascript:hidden"])
      assert.throws(() => setHeartbeat(file, wrong), { message: "The heartbeat's address must start with https://" });
    assert.deepEqual(saved(file), before);
    for (const right of ["https://made-up.example.invalid/1", "off"]) {
      setHeartbeat(file, right);
      assert.deepEqual(saved(file), { ...before, HEARTBEAT_URL: right });
    }
  }));

test("a token that a person types is never shown, and only a terminal can give it", async () => {
  const [input, output] = [new PassThrough(), new PassThrough()];
  let shown = "";
  output.on("data", (/** @type {Buffer} */ bytes) => (shown += bytes.toString()));
  const answer = ask("Token: ", input, output);
  input.write(`${TOKEN}x\x7f\r`);
  assert.equal(await answer, TOKEN);
  const stopped = ask("Token: ", input, output);
  input.write("\x03");
  await assert.rejects(stopped, /Nothing was saved/);
  assert.equal(shown, "Token: \nToken: \n");

  await withSecrets((file) => {
    const run = spawnSync(process.execPath, [join(root, "tools", "setup.mjs"), "secrets", file], {
      input: `${TOKEN}\n`,
      encoding: "utf8",
    });
    assert.equal(run.status, 1);
    assert.match(run.stderr, /A person has to run this in a terminal/);
    assert.throws(() => readFileSync(file), /ENOENT/);
  });
});

test("Telegram gets the address and the shared secret, and is asked what it kept", () =>
  withSecrets(async (file) => {
    createSecrets(file, TOKEN);
    await withServer(pretendTelegram(), async (api, asked) => {
      const { facts, problems } = await connectTelegram(file, "https://pager.example.invalid", false, api);
      assert.deepEqual(problems, []);
      assert.match(facts.join("\n"), /@made_up_bot sends .* to https:\/\/pager\.example\.invalid\/telegram/);
      assert.deepEqual(JSON.parse(asked.find(({ path }) => path.endsWith("/setWebhook"))?.body ?? ""), {
        url: "https://pager.example.invalid/telegram",
        secret_token: saved(file).TELEGRAM_SECRET,
        allowed_updates: ["message", "callback_query"],
      });
      const fixed = await connectTelegram(file, "http://127.0.0.1", true, api);
      assert.deepEqual(fixed.problems, []);
      assert.match(fixed.facts.join("\n"), /only to 127\.0\.0\.1/);
      assert.match(asked.findLast(({ path }) => path.endsWith("/setWebhook"))?.body ?? "", /"ip_address":"127.0.0.1"/);
      await assert.rejects(connectTelegram(file, "http://pager.example.invalid", false, api), /start with https/);
    });
    const kept = { url: "", allowed_updates: ["message"], last_error_date: 1, last_error_message: "Wrong response" };
    await withServer(pretendTelegram(kept), async (api) => {
      const { facts, problems } = await connectTelegram(file, "https://pager.example.invalid", false, api);
      assert.match(problems.join("\n"), /kept another address[^]*doesn't send every kind/);
      assert.match(facts.join("\n"), /1970-01-01T00:00:01.000Z: Wrong response/);
    });
  }));

test("a problem with Telegram never shows the token", () =>
  withSecrets(async (file) => {
    createSecrets(file, TOKEN);
    /** @param {string} api @param {RegExp} reason */
    const fails = (api, reason) =>
      assert.rejects(
        connectTelegram(file, "https://pager.example.invalid", false, api),
        (/** @type {Error} */ error) => {
          assert.match(error.message, reason);
          assert.ok(!`${error.stack} ${String(error.cause)}`.includes(TOKEN));
          return true;
        },
      );
    await withServer(refuses(400, `Failed to resolve host for ${TOKEN}`), (api) => fails(api, /--fixed-ip/));
    await withServer(refuses(401, "Unauthorized"), (api) => fails(api, /--replace-token/));
    await withServer(
      () => [502, "<html>"],
      (api) => fails(api, /no usable answer to getMe/),
    );
    await fails("http://127.0.0.1:1", /no usable answer to getMe/);
  }));

test("the owner lists who is connected, and removes a person", () =>
  withSecrets(async (file) => {
    createSecrets(file, TOKEN);
    const authorization = `Bearer ${saved(file).OWNER_SECRET}`;
    await withServer(
      ({ path }) => [200, path === "/people" ? ["alex", "sam"] : "removed"],
      async (address, asked) => {
        assert.deepEqual(await people(file, address), ["alex", "sam"]);
        await removePerson(file, address, "sam");
        assert.deepEqual(asked, [
          { path: "/people", body: "", authorization },
          { path: "/remove", body: "sam", authorization },
        ]);
      },
    );
    await withServer(
      () => [404, "sam isn't connected, so nothing was changed"],
      (address) => assert.rejects(removePerson(file, address, "sam"), /404: sam isn't connected/),
    );
    // Whatever answers at a wrong address must not count, and its text isn't printed as a name.
    for (const reply of ["<html>", "[1]", '["Not a name"]'])
      await withServer(
        () => [200, reply],
        async (address) => {
          await assert.rejects(people(file, address), /isn't a list of names/);
          await assert.rejects(removePerson(file, address, "sam"), /isn't the Worker's/);
        },
      );
  }));

test("a person gets a link with a code, and a refusal says why", () =>
  withSecrets(async (file) => {
    createSecrets(file, TOKEN);
    await withServer(pretendTelegram(), async (api) => {
      await withServer(
        () => [200, "ABCDEFGHJKMNPQRS"],
        async (address, asked) => {
          assert.equal(await inviteLink(file, address, "alex", api), "https://t.me/made_up_bot?start=ABCDEFGHJKMNPQRS");
          const authorization = `Bearer ${saved(file).OWNER_SECRET}`;
          assert.deepEqual(asked, [{ path: "/invite", body: "alex", authorization }]);
        },
      );
      await withServer(
        () => [401, "the secret is missing or wrong"],
        (address) => assert.rejects(inviteLink(file, address, "alex", api), /401: the secret is missing or wrong/),
      );
      await withServer(
        () => [200, "<html>"],
        (address) => assert.rejects(inviteLink(file, address, "alex", api), /isn't a code/),
      );
      await assert.rejects(inviteLink(file, "http://127.0.0.1:1", "alex", api), /127\.0\.0\.1:1 gave no answer/);
    });
  }));

test("a stored name needs an example", () => {
  const source = `storage.put("count", 1); keep("text", text); stored(&self.storage, "told");
    format!("line:{line}"); format!("https://object{path}"); env.var("PLAN")`;
  const examples = "/// Stored as `count`, `text` and `line:`.";
  assert.deepEqual(withoutExample([source], examples), [
    "crates/cloudflare/tests/saved.rs: stored name told has no example",
  ]);
});
