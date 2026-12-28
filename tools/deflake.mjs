// Repeats one test, to see how often it fails. The workflow "Deflake" sets TEST to its name, and RUNS to how often.
import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { testNames } from "./honesty.mjs";
import { git, isMain, lines, read, root } from "./lib.mjs";
import { quintEnvironment } from "./model.mjs";
import { failuresOf } from "./report.mjs";

const MOST = 50;
/** The workflow is stopped after two hours, and would then say nothing. */
const LONGEST_MS = 100 * 60_000;

/** @typedef {{ file: string, name: string }} Test */

/** Every test of the project that can run alone.
 * @returns {Test[]} */
export const testList = () =>
  lines(git("ls-files", "crates/*.rs", "*.test.ts", "*.test.mjs")).flatMap((file) =>
    [...new Set(testNames(read(file)))].map((name) => ({ file, name })),
  );

/** @param {string} name @param {string} runs @param {Test[]} list */
export function wrongInput(name, runs, list) {
  if (!/^\d{1,2}$/.test(runs) || Number(runs) < 1 || Number(runs) > MOST)
    return `RUNS must be a number from 1 to ${MOST}`;
  return list.some((test) => test.name === name) ? undefined : "There is no test with this name";
}

/** @param {Test} test */
export const commandFor = ({ file, name }) =>
  file.endsWith(".rs")
    ? `cargo nextest run --locked --workspace --retries 0 -E`.split(" ").concat(`test(/(^|::)${name}$/)`)
    : [process.execPath, "--test", `--test-name-pattern=^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`, file];

/** Whether a test ran and passed. Node.js also ends well if no test had the name.
 * @param {string} log */
export const ran = (log) => /^ℹ pass [1-9]/m.test(log) || /\b[1-9]\d* passed/.test(log);

if (isMain(import.meta.url)) {
  const { TEST: name = "", RUNS: given = "" } = process.env;
  const list = testList();
  const test = list.find((one) => one.name === name);
  const wrong = wrongInput(name, given, list);
  if (!test || wrong) {
    console.error(wrong);
    process.exit(2);
  }
  const folder = join(root, ".logs", "deflake");
  mkdirSync(folder, { recursive: true });
  const [command = "", ...args] = commandFor(test);
  const env = test.file.endsWith(".rs") ? { ...process.env, ...quintEnvironment() } : process.env;
  const began = Date.now();
  let [runs, failed, end] = [0, 0, ""];
  while (runs < Number(given) && !end) {
    const { status, stdout, stderr } = spawnSync(command, args, {
      cwd: root,
      env,
      encoding: "utf8",
      maxBuffer: 1 << 28,
    });
    const log = `${stdout}${stderr}`;
    if (status === 0 && !ran(log)) throw new Error(`The test didn't run:\n${log}`);
    const [failure] = status === 0 ? [] : failuresOf({ name: "deflake", kind: "test", fix: "" }, log);
    // It didn't compile, or the runtime didn't start.
    if (failure && !failure.tests) throw new Error(`The test never got a result:\n${log}`);
    runs += 1;
    if (failure) {
      if (failed === 0) writeFileSync(join(folder, "first-failure.log"), log);
      failed += 1;
    }
    console.log(`${runs}: ${failure ? "failed" : "passed"}`);
    if (failure?.input) end = `It isn't flaky: a random case found a real failure. ${failure.fix}`;
    else if (Date.now() - began > LONGEST_MS) end = `Stopped early, after ${LONGEST_MS / 60_000} minutes.`;
  }
  const text = `\`${name}\` failed in ${failed} of ${runs} runs (${Math.round((100 * failed) / runs)}%). ${end}`.trim();
  writeFileSync(join(folder, "result.md"), `${text}\n`);
  console.log(text);
  if (failed > 0 || runs < Number(given)) process.exitCode = 1;
}
