// Plants every broken example and expects its check to reject it (CHK-6).
// Usage: gates.mjs [--part=K/N | TEXT]. TEXT runs only the rules that contain it
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { CASES } from "../tests/gates/cases.mjs";
import { CHECKS } from "./check.mjs";
import { git, isMain, lines, part, report, root } from "./lib.mjs";

const copy = join(root, "target", "gates", "work");

/** Seconds that the examples of a check took in CI on 27 December 2026. The others take less than ten. */
const SECONDS = new Map([
  ["journey", 108],
  ["mutants", 60],
  ["unit", 42],
  ["proof", 40],
  ["wasm-lint", 36],
  ["coverage", 16],
  ["model", 14],
  ["wasm", 11],
]);

/** @param {string} check */
const seconds = (check) => SECONDS.get(check) ?? 2;

/**
 * Shares the examples between parts that take about as long. Those of one check stay together, and reuse its build.
 * @param {import("../tests/gates/cases.mjs").Case[]} cases
 * @param {number} parts
 */
export function shares(cases, parts) {
  const found = Array.from({ length: parts }, () => ({ total: 0, cases: /** @type {typeof cases} */ ([]) }));
  for (const check of [...new Set(cases.map((example) => example.check))].toSorted((a, b) => seconds(b) - seconds(a))) {
    const lightest = found.reduce((least, next) => (next.total < least.total ? next : least));
    lightest.total += seconds(check);
    lightest.cases.push(...cases.filter((example) => example.check === check));
  }
  return found.map((share) => share.cases);
}

/** @param {string[]} args */
const inCopy = (...args) => {
  const run = spawnSync("git", args, { cwd: copy, encoding: "utf8" });
  if (run.status !== 0) throw new Error(`git ${args.join(" ")}\n${run.stderr}`);
  return run.stdout.trim();
};

/** A copy of the project with a history of its own, so that nothing here can touch the real one. */
function prepare() {
  rmSync(copy, { recursive: true, force: true });
  for (const file of lines(git("ls-files", "--cached", "--others", "--exclude-standard"))) {
    if (existsSync(join(root, file))) cpSync(join(root, file), join(copy, file));
  }
  const install = spawnSync("pnpm", ["install", "--frozen-lockfile", "--prefer-offline"], {
    cwd: copy,
    encoding: "utf8",
  });
  if (install.status !== 0) throw new Error(install.stdout + install.stderr);
  inCopy("init", "--quiet", "--initial-branch=main");
  inCopy("config", "user.name", "gates");
  inCopy("config", "user.email", "gates@example.invalid");
  inCopy("config", "core.autocrlf", "false");
  inCopy("add", "--all");
  inCopy("commit", "--quiet", "--message", "chore: start");
  return inCopy("rev-parse", "HEAD");
}

/** A file's text, or nothing if it doesn't exist yet.
 * @param {string} path */
function current(path) {
  try {
    return readFileSync(path, "utf8");
  } catch {
    return "";
  }
}

/**
 * @param {import("../tests/gates/cases.mjs").Case} example
 * @param {string} start
 * @returns {string | undefined} what went wrong
 */
function reject(example, start) {
  const { rule, check, file, add, find, put, message, env: extra, expect } = example;
  if (file) {
    const path = join(copy, file);
    const before = current(path);
    if (find && !before.includes(find)) return `${rule}: ${file} no longer has the text that this example replaces`;
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, find ? before.replaceAll(find, () => put ?? "") : `${before}\n${add}\n`);
    inCopy("add", "--all");
  }
  if (message) inCopy("commit", "--quiet", "--allow-empty", "--message", message);
  const env = {
    ...process.env,
    CHECK_BASE: start,
    // The examples test the strict rules, also in a run where form is only a hint.
    GUEST: "",
    CARGO_TARGET_DIR: join(root, "target", "gates", "cargo"),
    ...extra,
  };
  const run = spawnSync(process.execPath, ["tools/check.mjs", "only", check], { cwd: copy, env, encoding: "utf8" });
  const output = run.stdout + run.stderr;
  inCopy("reset", "--quiet", "--hard", start);
  inCopy("clean", "--quiet", "-fd");
  if (run.status === 0) return `${rule}: ${check} accepted a broken example`;
  return expect.test(output) ? undefined : `${rule}: ${check} failed for another reason\n${output}`;
}

if (isMain(import.meta.url)) {
  const [at, parts] = part(process.argv);
  const text = process.argv.slice(2).find((arg) => !arg.startsWith("--")) ?? "";
  const chosen = (shares(CASES, parts)[at - 1] ?? []).filter(({ rule, check }) => `${rule} ${check}`.includes(text));
  const problems = CHECKS.filter(({ name }) => name !== "gates" && !CASES.some(({ check }) => check === name)).map(
    ({ name }) => `${name} has no broken example in tests/gates/cases.mjs`,
  );
  if (!chosen.length) problems.push("No broken example was tried, so nothing was tested");
  const start = prepare();
  for (const example of chosen) {
    const began = Date.now();
    const problem = reject(example, start);
    console.log(
      `${problem ? "ACCEPTED" : "rejected"} ${example.check}: ${example.rule} (${((Date.now() - began) / 1000).toFixed(1)} s)`,
    );
    if (problem) problems.push(problem);
  }
  report(problems);
  console.log(`${chosen.length} broken examples, ${problems.length} problems`);
}
