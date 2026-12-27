// Finds requirements, decisions, threats, failures and proofs by code or by words (AGT-10, AGT-11).
// Usage: find.mjs CODE | WORDS. As a hook, it reads the prompt from standard input: find.mjs --hook
import { readFileSync } from "node:fs";
import { git, isMain, lines, read } from "./lib.mjs";

/** @typedef {{ code: string, file: string, line: number, text: string }} Entry */

const ROW = /^\| ([A-Z]+-\d+) \| (.+) \|$/;
const RECORD = /^# (ADR-\d+): (.+)$/;

/**
 * Everything with a code of its own, and where it is defined.
 * @param {string} file
 * @param {string} text
 * @returns {Entry[]}
 */
export const entries = (file, text) =>
  text.split("\n").flatMap((line, at) => {
    const [, code = "", rest = ""] = line.match(ROW) ?? line.match(RECORD) ?? [];
    return code ? [{ code, file, line: at + 1, text: rest.replaceAll(" | ", ". ") }] : [];
  });

/** Words that say little about the subject. */
const COMMON = new Set(
  "a an and are as at be but by can do does for from get has have how i if in is it its let me my need not of on or our please should so some that the then there this to up was we what when where which will with you".split(
    " ",
  ),
);

/** Words that people use, and the ones the documents use for the same thing. */
const SAME = new Map(
  Object.entries({
    twice: "repeated",
    again: "repeated",
    duplicate: "repeated",
    retry: "repeated",
    lost: "lost crash",
    restart: "crash restart",
    dies: "crash",
    missing: "lost missing",
    password: "secret",
    token: "secret",
    key: "secret",
    credentials: "secret",
    slow: "time minutes slowest",
    faster: "fast time minutes",
    quicker: "fast time minutes",
    forever: "budget limit time",
    crate: "crate dependency",
    library: "dependency",
    package: "package dependency",
    npm: "package javascript",
    undo: "rollback previous",
    revert: "rollback previous",
    broke: "failure failing repair",
    fix: "fix repair",
    repo: "repository",
    broken: "failure failing",
    docs: "document",
    typo: "spelling",
    hack: "threat fake",
    fake: "fake",
    release: "release version",
    lint: "lint clippy oxlint",
  }),
);

/** @param {string} text */
const words = (text) =>
  (text.toLowerCase().match(/[a-z0-9]+/g) ?? [])
    .filter((word) => word.length > 1 && !COMMON.has(word))
    .map((word) => word.replace(/(ing|ed|es|s)$/, ""));

/**
 * The best matches for a vague request. Rare words count for more, and long texts for less.
 * Review findings (F-1) are left out: they repeat the words of the rules they are about.
 * @param {string} request
 * @param {Entry[]} all
 */
export function search(request, all) {
  const rules = all.filter(({ code }) => !code.startsWith("F-"));
  const documents = rules.map((entry) => ({ entry, words: new Set(words(`${entry.code} ${entry.text}`)) }));
  const wanted = [...new Set(words(request.toLowerCase().replace(/[a-z]+/g, (word) => SAME.get(word) ?? word)))];
  /** @param {string} word */
  const weight = (word) =>
    Math.log((documents.length + 1) / (documents.filter((document) => document.words.has(word)).length + 1));
  return documents
    .map((document) => ({
      entry: document.entry,
      score:
        wanted.filter((word) => document.words.has(word)).reduce((sum, word) => sum + weight(word), 0) /
        (30 + document.words.size),
    }))
    .filter(({ score }) => score > 0)
    .toSorted((a, b) => b.score - a.score)
    .slice(0, 3)
    .map(({ entry }) => entry);
}

/** @param {string} code */
const citedBy = (code) => {
  try {
    return lines(git("grep", "-lwF", code, "--", ":!docs/prd.md", ":!CHANGELOG.md")).slice(0, 5);
  } catch {
    return []; // git grep fails when nothing matches
  }
};

/** @param {Entry} entry @param {number} [most] */
const show = ({ code, file, line, text }, most = 160) => {
  const files = (code === "Recipe" ? [] : citedBy(code)).filter((name) => name !== file);
  const short = text.length > most ? `${text.slice(0, most)}…` : text;
  return `${code} (${file}:${line}): ${short}${files.length > 0 ? `\n  See also: ${files.join(", ")}` : ""}`;
};

/** Every coded entry in the project's documents, and each recipe. */
export function index() {
  const files = ["PROOFS.md", ...lines(git("ls-files", "docs"))].filter((file) => file.endsWith(".md"));
  const guide = "docs/guides/recipes.md";
  const recipes = read(guide)
    .split("\n")
    .flatMap((line, at) =>
      line.startsWith("## ") ? [{ code: "Recipe", file: guide, line: at + 1, text: line.slice(3) }] : [],
    );
  return [...files.flatMap((file) => entries(file, read(file))), ...recipes];
}

if (isMain(import.meta.url)) {
  const hook = process.argv[2] === "--hook";
  const request = hook
    ? (/** @type {{ prompt?: string }} */ (JSON.parse(readFileSync(0, "utf8"))).prompt ?? "")
    : process.argv.slice(2).join(" ");
  const all = index();
  const exact = all.filter(({ code }) => code === request.trim().toUpperCase());
  const found = exact.length > 0 ? exact : search(request, all);
  if (found.length > 0)
    console.log(
      `${hook ? "Possibly related in this project:\n" : ""}${found.map((entry) => show(entry, exact.length > 0 ? 2000 : 160)).join("\n")}`,
    );
  else if (!hook) console.log("Nothing found. Try other words, or read AGENTS.md");
  if (hook)
    console.log(
      "For a new request, write a task card before you use any tool: Goal, Files, Done when, Left alone (AGT-12). A question, a lookup and a small job need one too.",
    );
}
