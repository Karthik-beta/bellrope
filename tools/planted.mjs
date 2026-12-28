// Plants every bug of tests/gates/planted.mjs in a copy, and expects the simulator of the whole pager to catch it (SIM-6).
// Usage: planted.mjs [TEXT]. TEXT tries only the bugs that contain it
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { PLANTED } from "../tests/gates/planted.mjs";
import { git, isMain, lines, read, report, root } from "./lib.mjs";

/** Why a bug can't be planted, if its text isn't in the file exactly once.
 * @param {{ bug: string, file: string, find: string }} planted @param {string} text */
export function misplaced({ bug, file, find }, text) {
  const times = text.split(find).length - 1;
  return times === 1
    ? undefined
    : `${bug}: ${file} has the text of this planted bug ${times} times, not once. Correct \`find\` in tests/gates/planted.mjs, so that it plants the same bug`;
}

/** What the simulator said about a bug: whether that is a problem, and what the table shows.
 * @param {{ bug: string, missed?: string, saved?: string }} planted @param {boolean} failed @param {string} output */
export function verdictOn({ bug, missed, saved }, failed, output) {
  const seeds = [...output.matchAll(/^seed (\d+), commit/gm)].map(([, seed]) => Number(seed));
  const seed = seeds.length > 0 ? Math.min(...seeds) : undefined;
  const row = `| ${bug} | ${seed === undefined ? "Missed" : "Caught"} | ${seed === undefined ? (missed ?? "") : seed + 1} |`;
  if (failed && seed === undefined) return { row, problem: `${bug}: the test failed, but no seed did\n${output}` };
  if (seed === undefined && !missed) return { row, problem: `${bug}: no seed caught it` };
  if (seed !== undefined && missed) return { row, problem: `${bug}: seed ${seed} catches it now. Remove \`missed\`` };
  if (saved && !output.includes(`${saved}: `))
    return { row, problem: `${bug}: the saved failure ${saved} doesn't show it any more. Save it again` };
  return { row, problem: undefined };
}

if (isMain(import.meta.url)) {
  const copy = join(root, "target", "planted");
  for (const name of ["crates", "spec"]) rmSync(join(copy, name), { recursive: true, force: true });
  for (const file of lines(git("ls-files", "--cached", "--others", "--exclude-standard", "Cargo.*", "crates", "spec")))
    if (existsSync(join(root, file))) {
      mkdirSync(dirname(join(copy, file)), { recursive: true });
      // Not copied, because a copy can keep its old time on Windows, and Cargo then uses the last build.
      writeFileSync(join(copy, file), readFileSync(join(root, file)));
    }
  const cargo = (/** @type {string[]} */ ...args) => {
    const run = spawnSync(
      "cargo",
      ["test", "--locked", "-p", "bellrope-cloudflare", "--test", "whole_pager", ...args],
      {
        cwd: copy,
        encoding: "utf8",
        maxBuffer: 1 << 28,
        // More than the 1,200 that run in CI, so that the list also shows which bugs need more.
        env: { ...process.env, CARGO_TARGET_DIR: join(copy, "target"), BELLROPE_PAGER_SEEDS: "10000" },
      },
    );
    return { failed: run.status !== 0, output: run.stdout + run.stderr };
  };
  const text = process.argv[2] ?? "";
  const chosen = PLANTED.filter(({ bug }) => bug.includes(text));
  /** @type {string[]} */
  const problems = chosen.length > 0 ? [] : ["No bug was planted, so nothing was tested"];
  const table = ["| Planted bug | Result | Seeds needed |", "| --- | --- | --- |"];
  // Without a bug first. Otherwise a broken simulator would seem to catch everything.
  const clean = cargo();
  if (clean.failed) problems.push(clean.output);
  for (const planted of clean.failed ? [] : chosen) {
    const before = read(planted.file);
    const wrong = misplaced(planted, before);
    if (wrong) {
      problems.push(wrong);
      continue;
    }
    const path = join(copy, planted.file);
    writeFileSync(
      path,
      before.replace(planted.find, () => planted.put),
    );
    const built = cargo("--no-run");
    // Every test goes on after another one failed, so the lowest seed is known.
    const found = built.failed ? built : cargo("--no-fail-fast");
    writeFileSync(path, before);
    const { row, problem } = built.failed
      ? {
          row: `| ${planted.bug} | Doesn't compile | |`,
          problem: `${planted.bug}: it doesn't compile\n${built.output}`,
        }
      : verdictOn(planted, found.failed, found.output);
    table.push(row);
    console.log(row);
    if (problem) problems.push(problem);
  }
  mkdirSync(join(root, ".logs"), { recursive: true });
  writeFileSync(join(root, ".logs", "planted.md"), `${table.join("\n")}\n`);
  report(problems);
  console.log(`${chosen.length} planted bugs, ${problems.length} problems`);
}
