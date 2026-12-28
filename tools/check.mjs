// Runs the project's checks. Usage: check.mjs fast [--json] | full [--group NAME] | only NAME | jobs
import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { BEHAVIOUR } from "./behaviour.mjs";
import { changedFiles, isMain, read, root } from "./lib.mjs";
import { quintEnvironment } from "./model.mjs";
import { failuresOf, localReport } from "./report.mjs";

const { coverage } = /** @type {{ coverage: { corePercent: number } }} */ (JSON.parse(read("budgets.json")));
const PACKAGES = /^(Cargo\.|crates\/[^/]+\/Cargo\.toml|package\.json|pnpm-|deny\.toml|fuzz\/Cargo\.|budgets\.json)/;
const RUST = /^(crates\/|Cargo\.)/;
/** The core never depends on the adapter (ARC-3), so a change to the adapter alone can't affect its proofs. */
const CORE = /^(crates\/core\/|Cargo\.|budgets\.json$)/;
const FORMATTED = ["tools", "tests", "*.json", ".oxlintrc.json", ".oxfmtrc.json"];
/** The code that the examples change, and the settings that decide whether a check rejects them. */
const GATED =
  /^(crates|spec|tests|fuzz)\/|^(Cargo\.|package\.json|pnpm-|budgets\.json|deny\.toml|rustfmt|tsconfig|knip|\.ox|_typos)/;
const MODEL = /^spec\/|^(package\.json|pnpm-)/;
const JOURNEY =
  /^(crates|\.claude\/skills|tests\/(skeleton|agents))\/|^(package\.json|mise\.toml|Cargo\.|docs\/guides\/alerts\.md)/;
const SCRIPTS = /\.(ts|mjs)$|^(package\.json|pnpm-|tsconfig|knip|\.ox)/;
/** Set BELLROPE_TYPES=official to check types with the official TypeScript compiler instead (TS-4). */
const TYPES = process.env.BELLROPE_TYPES === "official" ? "tsc" : "tsrs";
const SHARED = /^(tools\/|mise\.|\.devcontainer\/|\.github\/workflows\/)/;
/** Read only by checks that always run. A file that is neither here nor in the `files` of a check runs everything. */
const TEXT = /^(docs|LICENSES)\/|^([\w-]+\.(md|cff)|LICENSE-[\w-]+|REUSE\.toml|\.editorconfig)$/;

/**
 * @typedef {{ name: string, group: string, run: string[], fix: string, files?: RegExp, quick?: string[], slow?: boolean, env?: () => Record<string, string>, packages?: boolean, parts?: number, kind?: import("./report.mjs").Kind, reproduce?: string, docs?: string }} Check
 */

/**
 * `files` limits a check to matching changes. Without it, the check always runs.
 * `slow` checks run only in CI. `packages` marks a check that uses the JavaScript packages.
 * `parts` splits a check over that many jobs of CI. The script gets `--part=K/N`, and does its share.
 * The `documents` and `scripts` groups run in a small container, so that they answer first (CHK-7).
 * `kind`, `reproduce` and `docs` are for the report. Without them, a check is a rule that `check:one` repeats.
 * `quick` replaces the command in the fast check. For proofs, it skips proving Verus's own library again.
 * @type {Check[]}
 */
export const CHECKS = [
  { name: "rules", group: "documents", run: ["node", "tools/rules.mjs"], fix: "Correct each line listed above" },
  {
    name: "commits",
    group: "documents",
    docs: "CONTRIBUTING.md#commit-messages",
    run: ["node", "tools/commits.mjs"],
    fix: "Reword the commit: git commit --amend, or git rebase",
  },
  {
    name: "tools",
    group: "rust",
    files: /^(mise\.|Cargo\.|crates\/[^/]+\/Cargo\.toml|package\.json)/,
    run: ["node", "tools/doctor.mjs"],
    fix: "Run: mise run setup",
  },
  {
    name: "self-tests",
    group: "documents",
    kind: "test",
    run: ["node", "--test", "--test-reporter=dot", "tools/*.test.mjs"],
    fix: "Correct the script, not its test",
  },
  { name: "spelling", group: "documents", run: ["typos"], fix: "Run: typos --write-changes" },
  {
    name: "documents",
    group: "documents",
    run: ["node", "tools/documents.mjs"],
    fix: "Correct the link, code or command shown",
  },
  {
    name: "honesty",
    group: "documents",
    // CI also reads the pull request's text.
    reproduce: 'PR_BODY="$(gh pr view --json body --jq .body)" mise run check:one -- honesty',
    docs: "CONTRIBUTING.md#pull-requests",
    run: ["node", "tools/honesty.mjs"],
    fix: "Restore the test or give the reason. For the pull request's text, run: node tools/honesty.mjs list",
  },
  {
    name: "secrets",
    group: "documents",
    run: ["node", "tools/secrets.mjs"],
    fix: "Replace the secret where it was issued first. Then remove it from the commit",
  },
  {
    name: "ci-security",
    group: "scripts",
    files: /^\.github\//,
    run: ["zizmor", "--offline", "--quiet", ".github"],
    fix: "Follow the advice for each finding",
  },
  {
    name: "format",
    group: "rust",
    files: /^(crates\/|Cargo\.|rustfmt\.toml)/,
    run: ["cargo", "fmt", "--all", "--check"],
    fix: "Run: cargo fmt --all",
  },
  {
    name: "packages",
    group: "scripts",
    files: SCRIPTS,
    run: ["pnpm", "install", "--frozen-lockfile", "--prefer-offline"],
    fix: "Run: pnpm install, and commit pnpm-lock.yaml",
  },
  {
    name: "lint",
    group: "rust",
    files: RUST,
    run: ["cargo", "clippy", "--locked", "--workspace", "--all-targets", "--", "-D", "warnings"],
    fix: "Correct the code at the line shown",
  },
  {
    name: "unit",
    group: "rust",
    kind: "test",
    // The tests replay the Quint models, with the Quint from the JavaScript packages.
    files: /^(crates\/|Cargo\.|spec\/|package\.json|pnpm-)/,
    run: [
      "cargo",
      "nextest",
      "run",
      "--locked",
      "--workspace",
      "--retries",
      "0",
      "--no-fail-fast",
      "--status-level",
      "fail",
    ],
    packages: true,
    env: quintEnvironment,
    fix: "Correct the code, or the test if the behaviour was meant to change",
  },
  {
    name: "architecture",
    group: "rust",
    docs: "ARCHITECTURE.md",
    files: RUST,
    run: ["node", "tools/architecture.mjs"],
    fix: "Move the code to the adapter. The core decides, and never acts",
  },
  {
    name: "unused-crates",
    group: "rust",
    files: RUST,
    run: ["cargo", "machete"],
    fix: "Remove the dependency from Cargo.toml",
  },
  {
    name: "coverage",
    group: "proof",
    kind: "test",
    files: CORE,
    slow: true,
    run: [
      "cargo",
      "llvm-cov",
      "nextest",
      "--locked",
      "-p",
      "bellrope-core",
      "--fail-under-lines",
      String(coverage.corePercent),
    ],
    fix: "Add tests for the lines that never ran",
  },
  {
    name: "crate-policy",
    group: "proof",
    files: PACKAGES,
    slow: true,
    run: ["cargo", "deny", "--locked", "check"],
    fix: "Use another release or another crate",
  },
  {
    name: "fuzz-policy",
    group: "proof",
    files: PACKAGES,
    slow: true,
    run: ["cargo", "deny", "--manifest-path", "fuzz/Cargo.toml", "--config", "deny.toml", "--locked", "check"],
    fix: "Use another release or another crate",
  },
  {
    name: "supply",
    group: "proof",
    files: PACKAGES,
    slow: true,
    packages: true,
    run: ["node", "tools/supply.mjs"],
    fix: "Use another release or another package",
  },
  {
    name: "wasm-lint",
    group: "rust",
    files: RUST,
    slow: true,
    run: [
      "cargo",
      "clippy",
      "--locked",
      "--target",
      "wasm32-unknown-unknown",
      "-p",
      "bellrope-cloudflare",
      "--all-features",
      "--",
      "-D",
      "warnings",
    ],
    fix: "Correct the code at the line shown",
  },
  {
    name: "wasm",
    group: "rust",
    files: /^(crates\/core\/|Cargo\.)/,
    slow: true,
    run: ["cargo", "build", "--locked", "--release", "--target", "wasm32-unknown-unknown", "-p", "bellrope-core"],
    fix: "The core must build without Verus and without system access",
  },
  {
    name: "types",
    group: "scripts",
    files: SCRIPTS,
    run: ["pnpm", "exec", TYPES, "--project", "."],
    fix: "Correct the types. Don't use any",
  },
  {
    name: "script-lint",
    group: "scripts",
    files: SCRIPTS,
    run: ["pnpm", "exec", "oxlint", "--deny-warnings"],
    fix: "Follow the help text for each finding",
  },
  {
    name: "script-format",
    group: "scripts",
    files: SCRIPTS,
    run: ["pnpm", "exec", "oxfmt", "--check", ...FORMATTED],
    fix: `Run: pnpm exec oxfmt ${FORMATTED.join(" ")}`,
  },
  {
    name: "unused-scripts",
    group: "scripts",
    files: SCRIPTS,
    run: ["pnpm", "exec", "knip"],
    fix: "Remove the unused file, export or package",
  },
  {
    name: "model",
    group: "proof",
    kind: "proof",
    docs: "docs/engine.md",
    files: MODEL,
    slow: true,
    packages: true,
    run: ["node", "tools/model.mjs"],
    fix: "Read the steps that lead to the violation, then correct the model or the design",
  },
  {
    name: "journey",
    group: "journey",
    kind: "test",
    docs: "docs/guides/recipes.md#run-the-worker",
    files: JOURNEY,
    slow: true,
    packages: true,
    parts: 2,
    run: ["node", "tools/journey.mjs"],
    fix: "Correct the Worker. The runtime's log is shown above",
  },
  {
    name: "behaviour",
    group: "behaviour",
    docs: "docs/guides/recipes.md#change-behaviour-on-purpose",
    // CI also reads the pull request's text.
    reproduce: 'PR_BODY="$(gh pr view --json body --jq .body)" mise run check:one -- behaviour',
    files: BEHAVIOUR,
    slow: true,
    run: ["node", "tools/behaviour.mjs"],
    fix: "If you meant the change, add to the pull request's text: Behaviour changed: and its requirement. Otherwise correct the code",
  },
  {
    name: "mutants",
    group: "mutants",
    kind: "test",
    files: RUST,
    slow: true,
    parts: 3,
    run: ["node", "tools/mutants.mjs"],
    fix: "Add a test that fails for the change shown",
  },
  {
    name: "gates",
    group: "gates",
    kind: "test",
    files: GATED,
    slow: true,
    parts: 2,
    packages: true,
    run: ["node", "tools/gates.mjs"],
    fix: "Repair the check that accepted a broken example. Don't remove the example",
  },
  {
    name: "proof",
    group: "proof",
    kind: "proof",
    docs: "docs/guides/recipes.md#add-a-proof",
    files: CORE,
    run: ["node", "tools/proofs.mjs"],
    quick: ["node", "tools/proofs.mjs", "--quick"],
    fix: "Correct the code. Weakening the contract needs approval",
  },
];

/** These run in the small container, which each job builds for itself. */
export const SMALL = ["documents", "scripts"];

/**
 * @param {Check} check
 * @param {string[]} changed
 */
const applies = (check, changed) => !check.files || changed.some((file) => check.files?.test(file));

/** The checks that CI must run for these files. Shared tooling and files that nobody listed run everything.
 * @param {string[]} changed */
export const checksFor = (changed) => {
  const known = (/** @type {string} */ file) => TEXT.test(file) || CHECKS.some((check) => check.files?.test(file));
  return changed.some((file) => SHARED.test(file) || !known(file))
    ? CHECKS
    : CHECKS.filter((check) => applies(check, changed));
};

/** The jobs of CI for these checks, one for each part: "rust", "gates-1-of-2".
 * @param {Check[]} checks */
export const groupsOf = (checks) => [
  ...new Set(
    checks.flatMap(({ group, parts = 1 }) =>
      parts === 1 ? [group] : Array.from({ length: parts }, (_, at) => `${group}-${at + 1}-of-${parts}`),
    ),
  ),
];

/** The checks of one job, each with the command for its part. An unknown job has none.
 * @param {string} job
 * @param {Check[]} [affected] leaves out what the change can't affect */
export function checksIn(job, affected = CHECKS) {
  if (!groupsOf(CHECKS).includes(job)) return [];
  const [, group = job, at, parts] = job.match(/^(.+)-(\d+)-of-(\d+)$/) ?? [];
  const chosen = affected.filter((check) => check.group === group);
  const needsPackages = chosen.some((check) => check.packages);
  return CHECKS.filter((check) => chosen.includes(check) || (needsPackages && check.name === "packages")).map((check) =>
    at && check.group === group ? Object.assign({}, check, { run: [...check.run, `--part=${at}/${parts}`] }) : check,
  );
}

/** The end of a long log, short enough that a whole failure stays within 40 lines.
 * @param {string} log */
export const tail = (log, most = 34) =>
  log
    .trimEnd()
    .split("\n")
    .slice(-most)
    .map((line) => line.slice(0, 300))
    .join("\n");

/**
 * @param {Check} check
 * @param {string[]} run
 */
function start(check, [command = "", ...args]) {
  const env = { ...process.env, ...check.env?.() };
  const result = spawnSync(command, args, { cwd: root, env, encoding: "utf8", maxBuffer: 1 << 28 });
  const log = `${result.stdout ?? ""}${result.stderr ?? ""}${result.error ? `${result.error.message}\n` : ""}`;
  return { failed: result.status !== 0, log };
}

/** @param {string[]} args */
function main([mode, flag, group]) {
  if (mode === "jobs") {
    const chosen = process.env.CHECK_ALL === "false" ? checksFor(changedFiles()) : CHECKS;
    const skipped = CHECKS.filter((check) => !chosen.includes(check)).map((check) => check.name);
    const groups = groupsOf(chosen);
    const heavy = groups.some((name) => !SMALL.includes(name));
    console.log(`groups=${JSON.stringify(groups)}\nheavy=${heavy}\nskipped=${skipped.join(", ") || "none"}`);
    return;
  }
  let selected = CHECKS;
  if (mode === "fast") {
    const changed = changedFiles();
    selected = CHECKS.filter((check) => !check.slow && applies(check, changed));
  } else if (mode === "full" && flag === "--group") {
    selected = checksIn(group ?? "", process.env.CHECK_ALL === "false" ? checksFor(changedFiles()) : CHECKS);
  } else if (mode === "only") {
    selected = CHECKS.filter((check) => check.name === flag);
  } else if (mode !== "full" || flag) {
    selected = [];
  }
  if (!selected.length) {
    console.error("Usage: check.mjs fast [--json] | full [--group NAME] | only NAME | jobs");
    process.exit(2);
  }

  const json = mode === "fast" && flag === "--json";
  const started = Date.now();
  mkdirSync(join(root, ".logs"), { recursive: true });
  /** For the report of CI. The name stays in the file if the job is stopped.
   * @param {string | null} running
   * @param {import("./report.mjs").Failure[]} [failures] */
  const save = (running, failures = []) => {
    if (mode === "full") writeFileSync(join(root, ".logs", "result.json"), JSON.stringify({ running, failures }));
  };
  for (const check of selected) {
    const { name, quick, fix } = check;
    save(name);
    const run = mode !== "full" && quick ? quick : check.run;
    const began = Date.now();
    const { failed, log } = start(check, run);
    writeFileSync(join(root, ".logs", `${name}.log`), log);
    if (!failed) {
      if (mode === "full") for (const line of log.split("\n")) if (line.startsWith("::notice ")) console.log(line);
      continue;
    }
    // shortcut: a test that takes over a minute isn't repeated, so nothing says that it is flaky. Raise this if that hides one.
    const flaky = mode === "full" && check.kind === "test" && Date.now() - began < 60_000 && !start(check, run).failed;
    const failures = failuresOf(
      flaky
        ? { ...check, kind: "flaky", fix: "It passed when it was repeated. Find what changes between two runs" }
        : check,
      log,
    );
    save(null, failures);
    if (json) console.log(JSON.stringify(localReport(failures), null, 2));
    else console.error(`FAILED ${name}: ${run.join(" ")}\n${tail(log)}\nFix: ${fix}\nFull log: .logs/${name}.log`);
    process.exit(1);
  }
  save(null);
  if (json) {
    console.log(JSON.stringify(localReport([]), null, 2));
    return;
  }
  const left = CHECKS.filter(({ name }) => !selected.some((check) => check.name === name)).map((check) => check.name);
  const rest = left.length ? `. Not run, left for CI: ${left.join(", ")}` : "";
  console.log(
    `Passed in ${((Date.now() - started) / 1000).toFixed(1)} s: ${selected.map((check) => check.name).join(", ")}${rest}`,
  );
}

if (isMain(import.meta.url)) main(process.argv.slice(2));
