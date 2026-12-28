// Runs the Worker's tests in Cloudflare's own runtime on this machine. Usage: journey.mjs [--part=K/N]
import { spawnSync } from "node:child_process";
import { git, isMain, lines, part, root, spread } from "./lib.mjs";

/** Seconds that a file took in CI on 28 December 2026, with the start of the runtime. A new file counts as 30. */
const SECONDS = new Map([
  ["tests/skeleton/answers.test.ts", 130],
  ["tests/skeleton/pager.test.ts", 120],
  ["tests/agents/trial.test.ts", 40],
  ["tests/skeleton/demo.test.ts", 35],
  ["tests/skeleton/senders.test.ts", 25],
  ["tests/skeleton/telegram.test.ts", 1],
]);

/** The test files of one part. Together, the parts have every test file of the project.
 * @param {number} at
 * @param {number} parts */
export const testFiles = (at, parts) =>
  spread(
    lines(git("ls-files", "--cached", "--others", "--exclude-standard", "*.test.ts")),
    (file) => SECONDS.get(file) ?? 30,
    parts,
  )[at - 1] ?? [];

if (isMain(import.meta.url)) {
  // Only the broken example in tests/gates sets this. It needs one file to fail, not every file again.
  // A filter by name would hang: without a matching test, Node.js cleans up before the runtime has started.
  const only = process.env.BELLROPE_JOURNEY;
  const files = only ? [only] : testFiles(...part(process.argv));
  // One file at a time, because they build the Worker in the same folder. Without a file, Node.js would look for its own.
  if (!files.length) throw new Error("This part has no test file, so nothing was tested");
  const run = spawnSync(process.execPath, ["--test", "--test-concurrency=1", ...files], {
    cwd: root,
    stdio: "inherit",
  });
  process.exitCode = run.status ?? 1;
}
