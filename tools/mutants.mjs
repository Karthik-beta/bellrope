// Plants small bugs in the core and the adapter, and expects a test to catch each one (TST-2).
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { git, isMain, lines, part, read, report, root } from "./lib.mjs";

/**
 * cargo-mutants can't see inside `verus!`, and would report success after testing nothing.
 * This gives the same code as ordinary Rust, without the macro and the contracts.
 * @param {string} text
 */
export const withoutProofs = (text) =>
  text
    .replace(/^verus! \{$/m, "")
    .replace(/^\} \/\/ verus!$/m, "")
    .replace(/^(?:\/\/\/.*\n)*pub open spec fn [\s\S]*?^\}\n/gm, "")
    .replace(/^ {4,8}(requires|ensures)\n[\s\S]*?(?=^ {0,4}\{$)/gm, "")
    .replace(/^ +assert\(.*\);\n/gm, "")
    .replace(/-> \(\w+: (.+?)\)(?=\n)/g, "-> $1")
    .replace("use vstd::prelude::*;\n", "");

/** How many of `total` bugs part `at` tries, when they are dealt out in turn.
 * @param {number} total
 * @param {number} at
 * @param {number} parts */
export const dealt = (total, at, parts) => Math.ceil((total - at + 1) / parts);

if (isMain(import.meta.url)) {
  const [at, parts] = part(process.argv);
  // Only the broken example in tests/gates sets this. It needs one bug to be missed, not every bug again.
  const only = process.env.BELLROPE_MUTANTS;
  const copy = join(root, "target", "mutants");
  const sources = lines(git("ls-files", "crates/core/src"));
  for (const name of ["crates", "spec", "mutants.out"]) rmSync(join(copy, name), { recursive: true, force: true });
  for (const file of lines(git("ls-files", "Cargo.*", "crates", "spec")).filter((name) =>
    existsSync(join(root, name)),
  )) {
    cpSync(join(root, file), join(copy, file));
  }
  for (const source of sources) writeFileSync(join(copy, source), withoutProofs(read(source)));
  // Only tests that need no other tool: the proofs and the model have checks of their own.
  rmSync(join(copy, "crates/cloudflare/tests/engine.rs"));
  const cargo = (/** @type {string[]} */ ...args) =>
    spawnSync("cargo", ["mutants", ...args, ...choice], {
      cwd: copy,
      encoding: "utf8",
      // Every test runs again for each bug, so the simulator of the whole pager gets fewer seeds than in CI.
      env: { ...process.env, CARGO_TARGET_DIR: join(copy, "target"), BELLROPE_PAGER_SEEDS: "160" },
    });
  const choice = [
    ...sources.flatMap((source) => ["--file", source]),
    "--file",
    "crates/cloudflare/src/log.rs",
    "--file",
    "crates/cloudflare/src/pager.rs",
    "--file",
    "crates/cloudflare/src/plan_file.rs",
    "--file",
    "crates/cloudflare/src/saved.rs",
    "--file",
    "crates/cloudflare/src/senders.rs",
    "--file",
    "crates/cloudflare/src/telegram.rs",
    "--colors",
    "never",
    ...(only ? ["--re", only] : []),
  ];
  const total = lines(cargo("--list").stdout ?? "").length;
  const run = cargo(
    "--in-place",
    "--test-tool",
    "nextest",
    "--test-workspace",
    "true",
    "--no-shuffle",
    "--sharding",
    "round-robin",
    "--shard",
    `${at - 1}/${parts}`,
  );
  console.log(run.stdout, run.stderr);
  // How long each bug took to compile and to test.
  const outcomes = join(copy, "mutants.out", "outcomes.json");
  if (existsSync(outcomes)) cpSync(outcomes, join(root, ".logs", "mutants.json"));
  const list = (/** @type {string} */ name) => {
    const file = join(copy, "mutants.out", `${name}.txt`);
    return existsSync(file) ? lines(readFileSync(file, "utf8")) : [];
  };
  const caught = [...list("caught"), ...list("timeout")];
  const tried = caught.length + list("missed").length + list("unviable").length;
  report([
    ...(tried === dealt(total, at, parts)
      ? []
      : [`Tried ${tried} of the ${dealt(total, at, parts)} bugs in this part`]),
    ...list("missed").map((mutant) => `No test notices: ${mutant}`),
    ...(caught.some((mutant) => mutant.includes("core"))
      ? []
      : ["No mutant was made in the core, so nothing was tested"]),
  ]);
  console.log(`${caught.length} mutants caught, ${list("unviable").length} did not compile`);
}
