// Refuses what an agent may not do here (AGT-3, AGT-4). The agent's tool sends each action before it runs.
// shortcut: reads the command's text, so a determined agent can hide one. The sandbox and GitHub's rules stand behind it.
import { readFileSync } from "node:fs";
import { relative, resolve } from "node:path";
import { protectedIn } from "./honesty.mjs";
import { changedFiles, isMain, root } from "./lib.mjs";

/** @type {[RegExp, string][]} */
const COMMANDS = [
  [
    /\bgit\b[^;&|\n]*\bpush\b[^;&|\n]*(?:\s--force\S*|\s-[a-z]*f[a-z]*\b|\s\+\S+|\s--mirror\b|\s--delete\b)/,
    "Force pushes are not allowed",
  ],
  [
    /\bgh\b[^;&|\n]*\bpr\s+(?:-\S+\s+(?:[^-\s]\S*\s+)?)*merge\b|\/pulls\/\d+\/merge\b|\bmergePullRequest\b/,
    "Only the maintainer merges",
  ],
  [/\bmise\b[^;&|\n]*\sland\b|\bnode\b[^;&|\n]*\bland\.mjs\b/, "Only the maintainer merges"],
  [/\bgit\b[^;&|\n]*\bpush\b[^;&|\n]*(?:[\s:]|refs\/heads\/)main\b/, "Only the maintainer changes main"],
  [/\bwrangler(?:\.js)?\b[^;&|\n]*\s(?:deploy|rollback|delete|secret|versions)\b/, "Only the maintainer deploys"],
  [
    /\bmise\b[^;&|\n]*\s(?:deploy|rollback|destroy)\b|\bworker\.mjs\s+(?:deploy|rollback|destroy)\b/,
    "Only the maintainer deploys",
  ],
  [
    /\b(?:npm|pnpm|cargo|yarn)\b[^;&|\n]*\spublish\b|\bgh\b[^;&|\n]*\brelease\s+create\b/,
    "Only the maintainer publishes",
  ],
  [/\bgh\s+auth\s+token\b|\bwrangler(?:\.js)?\b[^;&|\n]*\bauth\s+token\b/, "Tokens stay out of the conversation"],
  [/\bgit\b[^;&|\n]*\b(?:commit|push)\b[^;&|\n]*\s--no-verify\b|\bcore\.hooksPath\b/i, "The Git hooks must run"],
  [/\bgit\b[^;&|\n]*\scommit\b[^;&|\n]*\s-[aeiopqsvz]*n[a-z]*\b/, "The Git hooks must run"],
];
/** The tools of a connector, such as mcp__github__merge_pull_request. */
const MERGE_TOOL = /merge_?pull_?request|auto_?merge/i;
const SECRET =
  /(?:^|[\s"'=/\\])(?:\.dev\.vars|\.(?:dev(?:\.\w*)?|env?(?:\.\w*)?)[*?][\w.*?-]*|\.env(?:\.[\w-]+)?|id_(?:rsa|ed25519)|[\w.-]+\.(?:pem|p12|pfx))(?=$|[\s"';|&)])/;
/** The shell drops quotes, so `gh pr "merge"` is the same command without them.
 * @param {unknown} command a connector may send something else */
const plain = (command) => (typeof command === "string" ? command.replace(/["']/g, "") : "");
const COMMIT = /\bgit\b[^;&|\n]*\scommit\b/;

/** @typedef {{ tool_name?: string, tool_input?: { command?: string, file_path?: string, notebook_path?: string } }} Call */

/** @param {string[]} files */
export const closed = (files) => {
  const found = protectedIn(files);
  return found.length > 0
    ? `${found.join(", ")} is protected (CHT-1). Say what should change, and let the maintainer start the session with BELLROPE_UNLOCK=1`
    : undefined;
};

/**
 * Why an action is refused, or nothing if it may run.
 * @param {Call} call
 * @param {boolean} unlocked whether the maintainer opened the protected paths for this session
 * @param {string[]} [uncommitted] the files that a commit could take in
 * @returns {string | undefined}
 */
export function refusal({ tool_name: tool = "", tool_input: input = {} }, unlocked, uncommitted = []) {
  const command = plain(input.command);
  const file = input.file_path ?? input.notebook_path ?? "";
  if (MERGE_TOOL.test(tool)) return "Only the maintainer merges";
  const rule = COMMANDS.find(([pattern]) => pattern.test(command));
  if (rule) return rule[1];
  if ([input.command ?? "", command, file].some((text) => SECRET.test(text)))
    return "Files like this hold secrets, and stay closed";
  if (unlocked) return undefined;
  if (COMMIT.test(command)) return closed(uncommitted);
  // A connector's tool may only read the file. finish.mjs notices one that changed it.
  if (!file || tool === "Read" || tool.startsWith("mcp__")) return undefined;
  return closed([relative(root, resolve(root, file)).replaceAll("\\", "/")]);
}

if (isMain(import.meta.url)) {
  const call = /** @type {Call} */ (JSON.parse(readFileSync(0, "utf8")));
  const uncommitted = COMMIT.test(plain(call.tool_input?.command)) ? changedFiles("HEAD") : [];
  const why = refusal(call, process.env.BELLROPE_UNLOCK === "1", uncommitted);
  if (why) {
    console.error(why);
    process.exitCode = 2;
  }
}
