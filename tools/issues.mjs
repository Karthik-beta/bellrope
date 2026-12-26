// Checks an issue and its comments against the agreed format. Text from GitHub is only read, never run as a command.
import { readFileSync } from "node:fs";
import { isMain, read, report } from "./lib.mjs";

/** @typedef {{ body: string | null, state: string, state_reason?: string | null, comments_url: string, labels: { name: string }[] }} Issue */

const SPEC = [
  "Context",
  "Current behaviour",
  "Expected behaviour",
  "Scope",
  "Out of scope",
  "Affected components",
  "Verification",
  "Assumptions and open questions",
  "References",
];
/**
 * @param {string} text
 * @param {string} name
 */
const heading = (text, name) => new RegExp(`^#{1,4} ${name}\\s*$`, "m").test(text);
/**
 * @param {string} text
 * @param {string} name
 */
const field = (text, name) => new RegExp(`^\\*\\*${name}:\\*\\*\\s*(?!\\*\\*|<|#)\\S`, "m").test(text);
/** @param {string | null} text */
const clean = (text) => (text ?? "").replaceAll("\r", "");

/**
 * @typedef {{ type: string[], area: string[], priority: string[], extra: string[], maximum: number }} Labels
 * @param {string | null} body
 * @param {string[]} names
 * @param {Labels} labels
 */
export function issueProblems(body, names, labels) {
  const text = clean(body);
  const found = [
    ...(heading(text, "Summary") ? [] : ["Missing section: Summary"]),
    ...["Problem", "Impact", "Acceptance criteria"]
      .filter((name) => !field(text, name))
      .map((name) => `Missing or empty: ${name}`),
    ...SPEC.filter((name) => !heading(text, name)).map((name) => `Missing section: ${name}`),
  ];
  const known = new Set(labels.extra);
  for (const kind of /** @type {const} */ (["type", "area", "priority"])) {
    const allowed = labels[kind].map((value) => `${kind}: ${value}`);
    allowed.forEach((name) => known.add(name));
    const count = names.filter((name) => allowed.includes(name)).length;
    if (count !== 1) found.push(`Needs exactly one ${kind} label, and has ${count}`);
  }
  for (const name of names) if (!known.has(name)) found.push(`Unknown label: ${name}`);
  if (names.length > labels.maximum) found.push(`Has ${names.length} labels. The most is ${labels.maximum}`);
  return found;
}

/** Only comments that call themselves an implementation plan are checked.
 * @param {string} body */
export function planProblems(body) {
  const text = clean(body);
  if (!heading(text, "Implementation plan")) return [];
  return [
    ...["Approach", "Risk", "Verification"]
      .filter((name) => !field(text, name))
      .map((name) => `Plan is missing: ${name}`),
    ...(text.includes("<summary>Technical plan</summary>") ? [] : ["Plan is missing the folded technical plan"]),
  ];
}

/** A finished issue needs a plan and a resolution (COM-7).
 * @param {{ state: string, state_reason?: string | null }} issue
 * @param {string[]} comments */
export function closingProblems(issue, comments) {
  if (issue.state !== "closed" || issue.state_reason !== "completed") return [];
  return ["Implementation plan", "Resolution"]
    .filter((name) => !comments.some((body) => heading(clean(body), name)))
    .map((name) => `Closed without a comment headed: ${name}`);
}

if (isMain(import.meta.url)) {
  const { issue } = /** @type {{ issue: Issue }} */ (
    JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH ?? "", "utf8"))
  );
  // shortcut: reads the first 100 comments, add paging when an issue passes that
  const reply = await fetch(`${issue.comments_url}?per_page=100`, {
    headers: { authorization: `Bearer ${process.env.GITHUB_TOKEN}` },
  });
  if (!reply.ok) throw new Error(`GitHub answered ${reply.status} when asked for the comments`);
  const comments = /** @type {{ body: string }[]} */ (await reply.json()).map((comment) => comment.body);
  report([
    ...issueProblems(
      issue.body,
      issue.labels.map((label) => label.name),
      /** @type {Labels} */ (JSON.parse(read(".github/labels.json"))),
    ),
    ...comments.flatMap(planProblems),
    ...closingProblems(issue, comments),
  ]);
}
