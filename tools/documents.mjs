// Keeps the documents true: links, codes, commands, records and length (DOC-6, DOC-8, DOC-9, AGT-1).
import { existsSync } from "node:fs";
import { join, posix } from "node:path";
import { entries } from "./find.mjs";
import { base, git, isMain, lines, read, report, root } from "./lib.mjs";

const HISTORY = /^docs\/prd\.md$/;

/** @param {string} text */
const withoutCode = (text) => text.replace(/^```[\s\S]*?^```/gm, "").replace(/`[^`\n]*`/g, "");

/** @param {string} heading */
const anchor = (heading) =>
  heading
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s_-]/gu, "")
    .trim()
    .replaceAll(" ", "-");

/**
 * Links to a file or heading that doesn't exist. Web addresses aren't opened.
 * @param {string} file
 * @param {string} text
 * @param {(path: string) => string | undefined} load gives the text of a file, or an empty text for a folder
 */
export function brokenLinks(file, text, load) {
  return [...withoutCode(text).matchAll(/\]\((?![a-z]+:)([^)#\s]*)(?:#([^)\s]*))?\)/g)].flatMap(
    ([, link = "", heading]) => {
      const path = link ? posix.normalize(posix.join(posix.dirname(file), link)) : file;
      const target = load(path);
      if (target === undefined) return [`${file}: ${link} doesn't exist (DOC-6)`];
      const headings = [...target.matchAll(/^#+ (.+)$/gm)].map(([, title = ""]) => anchor(title));
      return heading && !headings.includes(heading) ? [`${file}: ${path} has no heading #${heading} (DOC-6)`] : [];
    },
  );
}

/**
 * Codes that are defined twice, or used without a definition.
 * @param {[string, string][]} documents
 * @param {[string, string][]} users
 */
export function codeProblems(documents, users) {
  const defined = documents.flatMap(([file, text]) => entries(file, text));
  const codes = new Set(defined.map(({ code }) => code));
  const kinds = [...new Set(defined.map(({ code }) => code.replace(/\d+$/, "")))];
  const use = new RegExp(`(?<![\\w-])(?:${kinds.join("|")})\\d+\\b`, "g");
  return [
    ...defined
      .filter(({ code }, index) => defined.findIndex((other) => other.code === code) < index)
      .map(({ code, file }) => `${file}: ${code} is defined twice (DOC-8)`),
    ...users.flatMap(([file, text]) =>
      [...new Set(text.match(use))]
        .filter((code) => !codes.has(code))
        .map((code) => `${file}: ${code} isn't defined anywhere (DOC-8)`),
    ),
  ];
}

/**
 * Commands in documents that name a task or a check that doesn't exist.
 * @param {string} file
 * @param {string} text
 * @param {string[]} tasks
 * @param {string[]} checks
 */
export const wrongCommands = (file, text, tasks, checks) => [
  ...[...text.matchAll(/mise run ([\w:-]+)/g)]
    .filter(([, task = ""]) => !tasks.includes(task))
    .map(([, task]) => `${file}: there is no task ${task} (DOC-9)`),
  ...[...text.matchAll(/check:one -- ([\w-]+)/g)]
    .filter(([, check = ""]) => !checks.includes(check))
    .map(([, check]) => `${file}: there is no check ${check} (DOC-9)`),
];

/** @param {string} text */
const decision = (text) => text.match(/^## Decision$[\s\S]*?(?=^## )/m)?.[0].trim();

/**
 * An accepted decision may not be rewritten. A new record replaces it.
 * @param {string} file
 * @param {string} before
 * @param {string} now
 */
export const rewritten = (file, before, now) =>
  /^\*\*Status:\*\* Accepted/m.test(before) && decision(before) !== decision(now)
    ? [`${file}: an accepted decision can't be changed. Write a new record (DOC-9)`]
    : [];

/** @param {string} file */
const before = (file) => {
  try {
    return git("show", `${base()}:${file}`);
  } catch {
    return ""; // the file is new
  }
};

if (isMain(import.meta.url)) {
  const { CHECKS } = await import("./check.mjs");
  const files = lines(git("ls-files")).filter((file) => existsSync(join(root, file)));
  /** @type {[string, string][]} */
  const documents = files.filter((file) => file.endsWith(".md")).map((file) => [file, read(file)]);
  const coded = documents.filter(([file]) => file === "PROOFS.md" || file.startsWith("docs/"));
  /** @type {[string, string][]} */
  const users = files
    .filter(
      (file) =>
        /\.(md|mjs|ts|rs|toml|yml|qnt)$/.test(file) &&
        !HISTORY.test(file) &&
        !file.startsWith("tools/") &&
        !file.startsWith("tests/gates/"),
    )
    .map((file) => [file, read(file)]);
  const tasks = [...read("mise.toml").matchAll(/^\[tasks\."?([\w:-]+)"?\]$/gm)].map(([, task = ""]) => task);
  const { agents } = /** @type {{ agents: { instructionLines: number } }} */ (JSON.parse(read("budgets.json")));
  report([
    ...documents
      .filter(([file]) => !file.startsWith(".github/"))
      .flatMap(([file, text]) =>
        brokenLinks(file, text, (path) => {
          const known = files.includes(path) || files.some((name) => name.startsWith(`${path.replace(/\/$/, "")}/`));
          return known ? (files.includes(path) ? read(path) : "") : undefined;
        }),
      ),
    ...codeProblems(coded, users),
    ...documents.flatMap(([file, text]) =>
      HISTORY.test(file)
        ? []
        : wrongCommands(
            file,
            text,
            tasks,
            CHECKS.map(({ name }) => name),
          ),
    ),
    ...documents
      .filter(([file]) => file.startsWith("docs/decisions/"))
      .flatMap(([file, text]) => rewritten(file, before(file), text)),
    ...(read("AGENTS.md").trimEnd().split("\n").length > agents.instructionLines
      ? [`AGENTS.md has more than ${agents.instructionLines} lines (AGT-1)`]
      : []),
  ]);
}
