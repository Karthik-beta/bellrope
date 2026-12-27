// Refuses what an agent may not do here (AGT-3, AGT-4). The agent's tool sends each action before it runs.
// shortcut: reads the command's text, so a determined agent can hide one. The sandbox and GitHub's rules stand behind it.
import { readFileSync } from "node:fs";
import { relative, resolve } from "node:path";
import { protectedIn } from "./honesty.mjs";
import { isMain, root } from "./lib.mjs";

/** @type {[RegExp, string][]} */
const COMMANDS = [
  [
    /\bgit\b[^;&|\n]*\bpush\b[^;&|\n]*(?:\s--force\S*|\s-[a-z]*f[a-z]*\b|\s\+\S+|\s--mirror\b|\s--delete\b)/,
    "Force pushes are not allowed",
  ],
  [/\bgh\b[^;&|\n]*\bpr\s+merge\b|\/pulls\/\d+\/merge\b|\bmergePullRequest\b/, "Only the maintainer merges"],
  [/\bgit\b[^;&|\n]*\bpush\b[^;&|\n]*[\s:]main\b/, "Only the maintainer changes main"],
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
];
const SECRET =
  /(?:^|[\s"'=/\\])(?:\.dev\.vars|\.env(?:\.[\w-]+)?|id_(?:rsa|ed25519)|[\w.-]+\.(?:pem|p12|pfx))(?=$|[\s"';|&)])/;

/** @typedef {{ tool_name?: string, tool_input?: { command?: string, file_path?: string, notebook_path?: string } }} Call */

/**
 * Why an action is refused, or nothing if it may run.
 * @param {Call} call
 * @param {boolean} unlocked whether the maintainer opened the protected paths for this session
 * @returns {string | undefined}
 */
export function refusal({ tool_name: tool = "", tool_input: input = {} }, unlocked) {
  const command = input.command ?? "";
  const file = input.file_path ?? input.notebook_path ?? "";
  const rule = COMMANDS.find(([pattern]) => pattern.test(command));
  if (rule) return rule[1];
  if (SECRET.test(command) || SECRET.test(file)) return "Files like this hold secrets, and stay closed";
  if (!file || tool === "Read" || unlocked) return undefined;
  const path = relative(root, resolve(root, file)).replaceAll("\\", "/");
  const found = protectedIn([path]);
  return found.length > 0
    ? `${found.join(", ")} is protected (CHT-1). Say what should change, and let the maintainer start the session with BELLROPE_UNLOCK=1`
    : undefined;
}

if (isMain(import.meta.url)) {
  const why = refusal(/** @type {Call} */ (JSON.parse(readFileSync(0, "utf8"))), process.env.BELLROPE_UNLOCK === "1");
  if (why) {
    console.error(why);
    process.exitCode = 2;
  }
}
