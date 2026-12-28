// Checks commit messages. Usage: commits.mjs [FILE]. Without a file, checks every commit since the base.
import { readFileSync } from "node:fs";
import { base, git, hint, isGuest, isMain, report } from "./lib.mjs";

const TYPES = "feat|fix|docs|test|refactor|perf|build|ci|chore|proof|revert";
const SUBJECT = new RegExp(`^(${TYPES})(\\([a-z0-9-]+\\))?!?: \\S.{0,79}$`);
const AI =
  /^(co-authored-by|signed-off-by):.*\b(claude|anthropic|chatgpt|openai|codex|copilot|cursor|gemini|devin|aider)\b|\b(generated|created|written) (with|by) .*\b(AI|claude|chatgpt|codex|copilot|cursor|gemini|devin|aider)\b/im;

/**
 * @param {string} message
 * @param {boolean} [guest] whether someone new wrote it. Then the form of the first line is only a hint
 * @returns {string | undefined}
 */
export function problem(message, guest = false) {
  const text = message.replace(/^#.*$/gm, "").trim();
  const subject = text.split("\n")[0] ?? "";
  if (!guest && !SUBJECT.test(subject))
    return `"${subject}" does not follow "type: what changed". Types: ${TYPES.replaceAll("|", ", ")}`;
  if (!/^Signed-off-by: \S.* <\S+@\S+>$/m.test(text))
    return `"${subject}" has no sign-off. Add it with: git commit --amend --signoff --no-edit, or for several commits: git rebase --signoff origin/main`;
  if (AI.test(text)) return `"${subject}" credits an AI tool. Remove that line`;
  return undefined;
}

if (isMain(import.meta.url)) {
  const file = process.argv[2];
  const problems = file
    ? [problem(readFileSync(file, "utf8"))]
    : git("log", "--no-merges", "--format=%h %B%x00", `${base()}..HEAD`)
        .split("\0")
        .map((text) => text.trim())
        .filter(Boolean)
        .map((text) => {
          const at = text.indexOf(" ");
          const message = text.slice(at + 1);
          const found = problem(message, isGuest());
          if (!found && problem(message)) hint(`${text.slice(0, at)}: ${problem(message)}`);
          return found && `${text.slice(0, at)}: ${found}`;
        });
  report(problems.filter((found) => found !== undefined));
}
