// Runs the project's checks. Usage: check.mjs fast | full [--group NAME] | only NAME | jobs
import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { changedFiles, isMain, read, root } from "./lib.mjs";
import { quintEnvironment } from "./model.mjs";

const { coverage } = /** @type {{ coverage: { corePercent: number } }} */ (JSON.parse(read("budgets.json")));
const PACKAGES = /^(Cargo\.|crates\/[^/]+\/Cargo\.toml|package\.json|pnpm-|deny\.toml|fuzz\/Cargo\.|budgets\.json)/;
const RUST = /^(crates\/|Cargo\.|rustfmt\.toml)/;
const FORMATTED = ["tools", "tests", "*.json", ".oxlintrc.json", ".oxfmtrc.json"];
const GATED = /^(crates|spec|tests|fuzz)\/|^(Cargo\.|package\.json|budgets\.json)/;
const MODEL = /^(spec|crates)\/|^package\.json$/;
const JOURNEY =
  /^(crates|\.claude\/skills|tests\/(skeleton|agents))\/|^(package\.json|mise\.toml|Cargo\.|docs\/guides\/skeleton\.md)/;
const SCRIPTS = /\.(ts|mjs)$|^(package\.json|pnpm-|tsconfig|knip|\.ox)/;
/** Set BELLROPE_TYPES=official to check types with the official TypeScript compiler instead (TS-4). */
const TYPES = process.env.BELLROPE_TYPES === "official" ? "tsc" : "tsrs";
const SHARED = /^(tools\/|mise\.|\.devcontainer\/|\.github\/workflows\/)/;

/**
 * @typedef {{ name: string, group: string, run: string[], fix: string, files?: RegExp, quick?: string[], slow?: boolean, env?: () => Record<string, string>, packages?: boolean }} Check
 */

/**
 * `files` limits a check to matching changes. Without it, the check always runs.
 * `slow` checks run only in CI. `packages` marks a check that uses the JavaScript packages.
 * The `documents` group runs in a small container with only Git, Node.js and typos (CHK-7).
 * `quick` replaces the command in the fast check. For proofs, it skips proving Verus's own library again.
 * @type {Check[]}
 */
export const CHECKS = [
  { name: "rules", group: "documents", run: ["node", "tools/rules.mjs"], fix: "Correct each line listed above" },
  {
    name: "commits",
    group: "documents",
    run: ["node", "tools/commits.mjs"],
    fix: "Reword the commit: git commit --amend, or git rebase",
  },
  {
    name: "tools",
    group: "lint",
    files: /^(mise\.|Cargo\.|crates\/[^/]+\/Cargo\.toml|package\.json)/,
    run: ["node", "tools/doctor.mjs"],
    fix: "Run: mise run setup",
  },
  {
    name: "self-tests",
    group: "documents",
    files: /^(tools|\.github|docs)\/|^PROOFS\.md$/,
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
    group: "lint",
    files: /^\.github\//,
    run: ["zizmor", "--offline", "--quiet", ".github"],
    fix: "Follow the advice for each finding",
  },
  {
    name: "format",
    group: "lint",
    files: RUST,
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
    files: RUST,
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
    group: "supply",
    files: RUST,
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
    group: "supply",
    files: PACKAGES,
    slow: true,
    run: ["cargo", "deny", "--locked", "check"],
    fix: "Use another release or another crate",
  },
  {
    name: "fuzz-policy",
    group: "supply",
    files: PACKAGES,
    slow: true,
    run: ["cargo", "deny", "--manifest-path", "fuzz/Cargo.toml", "--config", "deny.toml", "--locked", "check"],
    fix: "Use another release or another crate",
  },
  {
    name: "supply",
    group: "supply",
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
    files: RUST,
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
    group: "model",
    files: MODEL,
    slow: true,
    packages: true,
    run: ["node", "tools/model.mjs"],
    fix: "Read the steps that lead to the violation, then correct the model or the design",
  },
  {
    name: "journey",
    group: "journey",
    files: JOURNEY,
    slow: true,
    packages: true,
    // One file at a time, because both build the Worker in the same folder.
    run: ["node", "--test", "--test-concurrency=1", "tests/skeleton/*.test.ts", "tests/agents/*.test.ts"],
    fix: "Correct the Worker. The runtime's log is shown above",
  },
  {
    name: "mutants",
    group: "mutants",
    files: RUST,
    slow: true,
    run: ["node", "tools/mutants.mjs"],
    fix: "Add a test that fails for the change shown",
  },
  {
    name: "gates",
    group: "gates",
    files: GATED,
    slow: true,
    packages: true,
    run: ["node", "tools/gates.mjs", "--quick"],
    fix: "Repair the check that accepted a broken example. Don't remove the example",
  },
  {
    name: "gates-slow",
    group: "gates-slow",
    files: GATED,
    slow: true,
    packages: true,
    run: ["node", "tools/gates.mjs", "--slow"],
    fix: "Repair the check that accepted a broken example. Don't remove the example",
  },
  {
    name: "proof",
    group: "proof",
    files: RUST,
    run: ["node", "tools/proofs.mjs"],
    quick: ["node", "tools/proofs.mjs", "--quick"],
    fix: "Correct the code. Weakening the contract needs approval",
  },
];

/**
 * @param {Check} check
 * @param {string[]} changed
 */
const applies = (check, changed) => !check.files || changed.some((file) => check.files?.test(file));

/** Groups that CI must run for these files. Changes to shared tooling run everything.
 * @param {string[]} changed */
export const groupsFor = (changed) => [
  ...new Set(
    CHECKS.filter((check) => changed.some((file) => SHARED.test(file)) || applies(check, changed)).map(
      (check) => check.group,
    ),
  ),
];

/** The end of a long log, short enough that a whole failure stays within 40 lines.
 * @param {string} log */
export const tail = (log, most = 34) =>
  log
    .trimEnd()
    .split("\n")
    .slice(-most)
    .map((line) => line.slice(0, 300))
    .join("\n");

/** @param {string[]} args */
function main([mode, flag, group]) {
  if (mode === "jobs") {
    const all = [...new Set(CHECKS.map((check) => check.group))];
    console.log(JSON.stringify(process.env.CHECK_ALL === "true" ? all : groupsFor(changedFiles())));
    return;
  }
  let selected = CHECKS;
  if (mode === "fast") {
    const changed = changedFiles();
    selected = CHECKS.filter((check) => !check.slow && applies(check, changed));
  } else if (mode === "full" && flag === "--group") {
    const chosen = CHECKS.filter((check) => check.group === group);
    const needsPackages = chosen.some((check) => check.packages);
    selected = CHECKS.filter((check) => check.group === group || (needsPackages && check.name === "packages"));
  } else if (mode === "only") {
    selected = CHECKS.filter((check) => check.name === flag);
  } else if (mode !== "full" || flag) {
    selected = [];
  }
  if (!selected.length) {
    console.error("Usage: check.mjs fast | full [--group NAME] | only NAME | jobs");
    process.exit(2);
  }

  const started = Date.now();
  mkdirSync(join(root, ".logs"), { recursive: true });
  for (const { name, run: complete, quick, fix, env: extra } of selected) {
    const run = mode !== "full" && quick ? quick : complete;
    const env = { ...process.env, ...extra?.() };
    const [command = "", ...args] = run;
    const result = spawnSync(command, args, { cwd: root, env, encoding: "utf8", maxBuffer: 1 << 28 });
    const log = `${result.stdout ?? ""}${result.stderr ?? ""}${result.error ? `${result.error.message}\n` : ""}`;
    writeFileSync(join(root, ".logs", `${name}.log`), log);
    if (result.status !== 0) {
      console.error(`FAILED ${name}: ${run.join(" ")}\n${tail(log)}\nFix: ${fix}\nFull log: .logs/${name}.log`);
      process.exit(1);
    }
  }
  const left = CHECKS.filter((check) => !selected.includes(check)).map((check) => check.name);
  const rest = left.length ? `. Not run, left for CI: ${left.join(", ")}` : "";
  console.log(
    `Passed in ${((Date.now() - started) / 1000).toFixed(1)} s: ${selected.map((check) => check.name).join(", ")}${rest}`,
  );
}

if (isMain(import.meta.url)) main(process.argv.slice(2));
