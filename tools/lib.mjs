import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

export const root = fileURLToPath(new URL("..", import.meta.url));
export const read = (file) => readFileSync(new URL(`../${file}`, import.meta.url), "utf8");
export const git = (...args) => execFileSync("git", args, { cwd: root, encoding: "utf8" }).trim();
export const lines = (text) => text.split("\n").filter(Boolean);

/** The commit this change starts from: given by CI, otherwise where it left main. */
export function base() {
  const given = process.env.CHECK_BASE;
  if (given && !/^0+$/.test(given)) return given;
  return git("merge-base", "HEAD", "origin/main");
}

/** Every file that differs from the base, including work that is not committed. */
export const changedFiles = () => [
  ...new Set([
    ...lines(git("diff", "--name-only", "--no-renames", base())),
    ...lines(git("ls-files", "--others", "--exclude-standard")),
  ]),
];

/** Prints each problem and exits with a failure if there is one. */
export function report(problems) {
  for (const problem of problems) console.error(problem);
  if (problems.length) process.exitCode = 1;
}
