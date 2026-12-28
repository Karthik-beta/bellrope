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
/** GitHub's own command, with the login of whoever runs it.
 * @param {string[]} args */
export const gh = (...args) =>
  execFileSync("gh", args, {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 1 << 28,
    stdio: ["ignore", "pipe", "pipe"],
  }).trim();
/** Whether CI checks a pull request from outside the project, or what is merged already. Only then is form a hint. */
export const isGuest = () => process.env.GUEST === "true";
/** Shows something on the pull request that doesn't have to be fixed.
 * @param {string} text */
export const hint = (text) => console.log(`::notice title=Only a hint. The maintainer takes care of it::${text}`);
/** The problems of form that must be fixed. For a guest there are none, and each is shown as a hint.
 * @param {string[]} problems */
export const formal = (problems) => {
  if (!isGuest()) return problems;
  problems.forEach(hint);
  return [];
};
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

/** Which part of a check to do, counted from 1: --part=2/3. Without it, the only part.
 * @param {string[]} args
 * @returns {[number, number]} */
export function part(args) {
  const given = args.find((arg) => arg.startsWith("--part"));
  if (!given) return [1, 1];
  const [, at = 0, parts = 0] = given.match(/^--part=(\d+)\/(\d+)$/)?.map(Number) ?? [];
  if (at < 1 || at > parts) throw new Error(`${given} isn't a part. Use --part=K/N, with K from 1 to N`);
  return [at, parts];
}

/**
 * Shares names between parts that take about as long, the slowest first.
 * @param {string[]} names
 * @param {(name: string) => number} seconds
 * @param {number} parts
 */
export function spread(names, seconds, parts) {
  const found = Array.from({ length: parts }, () => ({ total: 0, names: /** @type {string[]} */ ([]) }));
  for (const name of names.toSorted((a, b) => seconds(b) - seconds(a))) {
    const lightest = found.reduce((least, next) => (next.total < least.total ? next : least));
    lightest.total += seconds(name);
    lightest.names.push(name);
  }
  return found.map((share) => share.names);
}

/**
 * Prints each problem and exits with a failure if there is one.
 * @param {string[]} problems
 */
export function report(problems) {
  for (const problem of problems) console.error(problem);
  if (problems.length) process.exitCode = 1;
}
