// Plants small bugs in the core and the journey, and expects a test to catch each one (TST-2).
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { git, isMain, lines, read, report, root } from "./lib.mjs";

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

if (isMain(import.meta.url)) {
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
  for (const test of ["model", "engine"]) rmSync(join(copy, `crates/cloudflare/tests/${test}.rs`));
  const run = spawnSync(
    "cargo",
    [
      "mutants",
      "--in-place",
      "--test-tool",
      "nextest",
      "--test-workspace",
      "true",
      ...sources.flatMap((source) => ["--file", source]),
      "--file",
      "crates/cloudflare/src/journey.rs",
      "--file",
      "crates/cloudflare/src/pager.rs",
      "--file",
      "crates/cloudflare/src/plan_file.rs",
      "--file",
      "crates/cloudflare/src/saved.rs",
      "--file",
      "crates/cloudflare/src/senders.rs",
      "--no-shuffle",
      "--colors",
      "never",
    ],
    { cwd: copy, encoding: "utf8", env: { ...process.env, CARGO_TARGET_DIR: join(copy, "target") } },
  );
  console.log(run.stdout, run.stderr);
  const list = (/** @type {string} */ name) => {
    const file = join(copy, "mutants.out", `${name}.txt`);
    return existsSync(file) ? lines(readFileSync(file, "utf8")) : [];
  };
  const caught = [...list("caught"), ...list("timeout")];
  report([
    ...list("missed").map((mutant) => `No test notices: ${mutant}`),
    ...(caught.some((mutant) => mutant.includes("core"))
      ? []
      : ["No mutant was made in the core, so nothing was tested"]),
  ]);
  console.log(`${caught.length} mutants caught, ${list("unviable").length} did not compile`);
}
