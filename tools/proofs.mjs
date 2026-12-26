// Proves the core and applies the proof rules (PRF-1 to PRF-5). Usage: proofs.mjs [--quick]
import { spawnSync } from "node:child_process";
import { existsSync, rmSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import { git, isMain, lines, read, report, root } from "./lib.mjs";

/** Shortcuts that `--no-cheating` doesn't reject. */
const SHORTCUTS = [
  [/\baxiom\s+fn\b|\bbroadcast\s+axiom\b/, "states an axiom, which nothing proves"],
  [/\buninterp\s+spec\b/, "uses a specification without a meaning"],
  [/\bextern\s+"[^"]*"/, "calls a foreign function, which Verus can't see"],
  [/#!?\[\s*(verifier\b|verus::|cfg_attr\([^)]*verifier)/, "changes how Verus treats the code"],
  [/\bassume_specification\b|\b(assume|admit)\s*\(/, "assumes something without a proof"],
];

/**
 * @param {string} file
 * @param {string} text
 */
export const shortcuts = (file, text) =>
  text
    .split("\n")
    .flatMap((line, index) =>
      SHORTCUTS.filter(([pattern]) => /** @type {RegExp} */ (pattern).test(line.replace(/\/\/.*/, ""))).map(
        ([, why]) => `${file}:${index + 1}: ${String(why)} (PRF-3)`,
      ),
    );

/**
 * @typedef {{ function: string, rlimit: number, "time-micros": number }} Cost
 * @typedef {{ "verification-results": { verified: number, errors: number }, "times-ms": { smt: { "smt-run-module-times": { "function-breakdown"?: Cost[] }[] } } }} Result
 * @param {Result} result
 */
export const costs = (result) =>
  result["times-ms"].smt["smt-run-module-times"].flatMap((module) => module["function-breakdown"] ?? []);

/**
 * @param {Result} result
 * @param {{ minimumVerified: number, solverUnitsPerFunction: number }} budget
 */
export function budgetProblems(result, budget) {
  const { verified } = result["verification-results"];
  return [
    ...(verified < budget.minimumVerified
      ? [`Verus verified ${verified} items, fewer than the ${budget.minimumVerified} in budgets.json (PRF-5)`]
      : []),
    ...costs(result)
      .filter(({ rlimit }) => rlimit > budget.solverUnitsPerFunction)
      .map(
        (cost) =>
          `${cost.function}: the proof cost ${cost.rlimit} solver units, over the budget of ${budget.solverUnitsPerFunction} (PRF-4)`,
      ),
  ];
}

/** Verus sets this path to its own solver too late for Cargo, which then rebuilds everything on each run. */
function bundledSolver() {
  const exe = process.platform === "win32" ? ".exe" : "";
  const folder = (process.env.PATH ?? "")
    .split(delimiter)
    .find((entry) => existsSync(join(entry, `cargo-verus${exe}`)));
  return join(folder ?? "", `z3${exe}`);
}

/** @param {boolean} quick */
function main(quick) {
  const files = lines(git("ls-files", "crates/core/src")).filter((file) => file.endsWith(".rs"));
  const cheats = files.flatMap((file) => shortcuts(file, read(file)));
  if (cheats.length > 0) return report(cheats);

  const { proof } =
    /** @type {{ proof: { minimumVerified: number, solverUnitsPerFunction: number, solverSeconds: number } }} */ (
      JSON.parse(read("budgets.json"))
    );
  const target = join(root, "target", quick ? "proof-quick" : "proof-full");
  // A cached proof can hide a failure, so the full check always starts clean (PRF-1).
  if (!quick) rmSync(target, { recursive: true, force: true });
  // The quick check skips proving Verus's own library again. Only our own crates get --no-cheating (PRF-2).
  const mode = quick ? ["focus"] : ["verify", "--fwd-verus-args-to", "roots"];
  const flags = ["--no-cheating", "--output-json", "--time-expanded", "--rlimit", String(proof.solverSeconds)];
  // Cargo prints nothing for a crate it doesn't rebuild, so make sure that it does.
  for (const folder of ["verus/debug/build", "verus-partial/debug/build"]) {
    rmSync(join(target, folder, "bellrope-core"), { recursive: true, force: true });
  }
  const env = { ...process.env, CARGO_TARGET_DIR: target, VERUS_Z3_PATH: process.env.VERUS_Z3_PATH ?? bundledSolver() };
  const run = spawnSync("cargo", ["verus", ...mode, "--locked", "--check-toolchain", "--", ...flags], {
    cwd: join(root, "crates/core"),
    env,
    encoding: "utf8",
    maxBuffer: 1 << 28,
  });
  if (run.status !== 0) return report([run.stderr || run.stdout || String(run.error)]);
  const result = /** @type {Result} */ (JSON.parse(run.stdout.slice(run.stdout.indexOf("{"))));
  writeFileSync(join(root, ".logs", "proof-times.json"), JSON.stringify(costs(result), null, 2));
  report(budgetProblems(result, proof));
  const slowest = costs(result).toSorted((a, b) => b.rlimit - a.rlimit)[0];
  return console.log(
    `${result["verification-results"].verified} verified. Most costly: ${slowest?.function}, ${slowest?.rlimit} units, ${slowest?.["time-micros"]} µs`,
  );
}

if (isMain(import.meta.url)) main(process.argv.includes("--quick"));
