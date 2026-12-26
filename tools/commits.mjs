// Checks commit messages. Usage: commits.mjs [FILE]. Without a file, checks every commit since the base.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { base, git, report } from "./lib.mjs";

const TYPES = "feat|fix|docs|test|refactor|perf|build|ci|chore|proof|revert";
const SUBJECT = new RegExp(`^(${TYPES})(\\([a-z0-9-]+\\))?!?: \\S.{0,79}$`);
const AI = /^(co-authored-by|signed-off-by):.*\b(claude|anthropic|chatgpt|openai|codex|copilot|cursor|gemini|devin|aider)\b|\b(generated|created|written) (with|by) .*\b(AI|claude|chatgpt|codex|copilot|cursor|gemini|devin|aider)\b/im;

export function problem(message) {
  const text = message.replace(/^#.*$/gm, "").trim();
  const subject = text.split("\n")[0];
  if (!SUBJECT.test(subject)) return `"${subject}" does not follow "type: what changed". Types: ${TYPES.replaceAll("|", ", ")}`;
  if (AI.test(text)) return `"${subject}" credits an AI tool. Remove that line`;
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const file = process.argv[2];
  const messages = file
    ? [readFileSync(file, "utf8")]
    : git("log", "--no-merges", "--format=%B%x00", `${base()}..HEAD`).split("\0").map((text) => text.trim()).filter(Boolean);
  report(messages.map(problem).filter(Boolean));
}
