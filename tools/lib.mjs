import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath, pathToFileURL } from "node:url";

export const root = fileURLToPath(new URL("..", import.meta.url));
/** @param {string} file */
export const read = (file) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8").replaceAll("\r\n", "\n");
/** @param {string[]} args */
export const git = (...args) =>
  execFileSync("git", args, {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 1 << 28,
    stdio: ["ignore", "pipe", "pipe"],
  }).trim();
/** @param {string} text */
export const lines = (text) => text.split("\n").filter(Boolean);

/** The commit this change starts from: given by CI, otherwise where it left main. */
export function base() {
  const given = process.env.CHECK_BASE;
  if (given && !/^0+$/.test(given)) return given;
  return git("merge-base", "HEAD", "origin/main");
}

/** Every file that differs from the base, or from another commit, including work that is not committed. */
export const changedFiles = (from = base()) => [
  ...new Set([
    ...lines(git("diff", "--name-only", "--no-renames", from)),
    ...lines(git("ls-files", "--others", "--exclude-standard")),
  ]),
];

/** Whether this script was started directly, and not imported.
 * @param {string} url */
export const isMain = (url) => url === pathToFileURL(process.argv[1] ?? "").href;

/**
 * Prints each problem and exits with a failure if there is one.
 * @param {string[]} problems
 */
export function report(problems) {
  for (const problem of problems) console.error(problem);
  if (problems.length) process.exitCode = 1;
}
