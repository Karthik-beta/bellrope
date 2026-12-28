// Makes weakened checks visible: protected paths, removed tests and changed contracts (CHT-1, CHT-2, CHT-4).
// Usage: honesty.mjs [list]. CI sets PR_BODY to the pull request's text, even an empty one. When it isn't set, only tests are checked.
import { existsSync } from "node:fs";
import { join } from "node:path";
import { base, changedFiles, formal, git, isMain, lines, read, report, root } from "./lib.mjs";

/** What a change may not touch without saying so. A folder covers everything in it. */
export const PROTECTED = [
  "docs/prd.md",
  "spec/",
  "budgets.json",
  "tools/",
  "tests/gates/",
  ".github/",
  ".claude/",
  ".clusterfuzzlite/",
  ".devcontainer/",
  "mise.toml",
  "deny.toml",
  "REUSE.toml",
  "Cargo.toml",
  "pnpm-workspace.yaml",
  "rustfmt.toml",
  "tsconfig.json",
  "knip.json",
  ".oxlintrc.json",
  ".oxfmtrc.json",
  "_typos.toml",
];
const TESTS = /^(crates\/[^/]+\/(tests|src)|tests|tools)\/.*\.(rs|ts|mjs)$/;
const CONTRACTS = /^crates\/core\/src\/.*\.rs$/;

/** Ignores upper and lower case, because Windows and macOS open the same file either way.
 * @param {string[]} changed */
export const protectedIn = (changed) => {
  const files = changed.map((file) => file.toLowerCase());
  return PROTECTED.filter((path) => {
    const wanted = path.toLowerCase();
    return files.some((file) => (path.endsWith("/") ? file.startsWith(wanted) : file === wanted));
  });
};

/**
 * The names of the tests that run. A skipped test isn't listed, so skipping one counts as removing it.
 * @param {string} text
 * @returns {string[]}
 */
export function testNames(text) {
  const rust = [
    ...text.matchAll(/((?:^[ \t]*#\[[^\n]*(?:\n(?![ \t]*(?:pub )?fn )[^\n]*)*\n)+)[ \t]*(?:pub )?fn (\w+)/gm),
  ]
    .filter(([, attributes = ""]) => /#\[(test|quint_run)\b/.test(attributes) && !/\bignore\b/.test(attributes))
    .map(([, , name = ""]) => name);
  const properties = [...text.matchAll(/^\s*fn (\w+)\([^)]*\bin\b/gm)].map(([, name = ""]) => name);
  const scripts = [...text.matchAll(/^\s*test\("([^"]+)",(?!\s*\{[^}]*\bskip\b)/gm)].map(([, name = ""]) => name);
  const gates = [...text.matchAll(/\brule: "([^"]+)"/g)].map(([, name = ""]) => name);
  return [...rust, ...properties, ...scripts, ...gates];
}

/**
 * Each removed test needs a line in a commit message: Removed-test: NAME, #ISSUE and the reason.
 * @param {string[]} before
 * @param {string[]} now
 * @param {string} messages
 */
export const lostTests = (before, now, messages) =>
  [...new Set(before)]
    .filter((name) => !now.includes(name))
    .filter(
      (name) => !lines(messages).some((line) => line.startsWith(`Removed-test: ${name}, #`) && /, #\d+ \S/.test(line)),
    )
    .map(
      (name) =>
        `the test "${name}" no longer runs. Restore it, or add to the commit message: Removed-test: ${name}, #ISSUE reason (CHT-2)`,
    );

/**
 * What each function promises. A specification function counts as a whole, because contracts are built from them.
 * @param {string} text
 * @returns {Map<string, string>}
 */
function contracts(text) {
  const proven = (text.split(/^verus! \{$/m)[1] ?? "").split(/^\} \/\/ verus!$/m)[0] ?? "";
  // A whole function: one line, or everything up to the closing brace below its first letter.
  const functions = /^( *)(?:pub )?((?:open |closed )?(?:spec |proof )?)fn (\w+)([^\n]*\}$|[\s\S]*?^\1\}$)/gm;
  return new Map(
    [...proven.matchAll(functions)].map(([, indent = "", kind = "", name = "", whole = ""]) => {
      // The body starts at a brace on a line of its own, or else at the end of the first line.
      const [promise = ""] = whole.split(new RegExp(`^${indent}\\{$`, "m"));
      const kept = kind.includes("spec") ? whole : promise === whole ? (whole.split(/ \{/)[0] ?? "") : promise;
      return [name, kept.replace(/\/\/.*$/gm, "").replace(/\s+/g, " ")];
    }),
  );
}

/**
 * @param {string} before
 * @param {string} now
 */
export function changedContracts(before, now) {
  const [old, current] = [contracts(before), contracts(now)];
  return [...old].filter(([name, promise]) => current.get(name) !== promise).map(([name]) => name);
}

/**
 * @param {string} body the pull request's text
 * @param {string[]} paths
 * @param {string[]} functions
 */
export const unmentioned = (body, paths, functions) => [
  ...paths
    .filter((path) => !body.includes(path))
    .map((path) => `the pull request must say that it changes ${path} (CHT-1)`),
  ...functions
    .filter((name) => !body.includes(`\`${name}\``))
    .map((name) => `the pull request must say that the contract of \`${name}\` changed (CHT-4)`),
];

/** @param {string} file */
const before = (file) => {
  try {
    return git("show", `${base()}:${file}`);
  } catch {
    return ""; // the file is new
  }
};

if (isMain(import.meta.url)) {
  const changed = changedFiles();
  const paths = protectedIn(changed);
  const functions = changed
    .filter((file) => CONTRACTS.test(file))
    .flatMap((file) => changedContracts(before(file), existsSync(join(root, file)) ? read(file) : ""));
  if (process.argv[2] === "list") {
    console.log(
      `Protected paths changed: ${paths.join(", ") || "none"}\nContracts changed: ${functions.map((name) => `\`${name}\``).join(", ") || "none"}`,
    );
  } else {
    const files = changed.filter((file) => TESTS.test(file));
    const now = files.filter((file) => existsSync(join(root, file))).flatMap((file) => testNames(read(file)));
    const body = process.env.PR_BODY;
    const unsaid = body !== undefined ? unmentioned(body, paths, functions) : [];
    report([
      ...lostTests(
        files.flatMap((file) => testNames(before(file))),
        now,
        git("log", "--format=%B", `${base()}..HEAD`),
      ),
      // The list keeps the maintainer's own changes honest. Someone new can't know it, and the maintainer reads theirs.
      ...formal(unsaid),
    ]);
  }
}
