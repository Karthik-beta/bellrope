// Finds secrets before they are committed, and again in CI (CI-6).
// Usage: secrets.mjs [--staged]. shortcut: knows common formats only. GitHub's own scan covers many more.
import { base, git, isMain, report } from "./lib.mjs";

/** @type {[string, RegExp][]} */
const KINDS = [
  ["a private key", /-----BEGIN (?:[A-Z]+ )*PRIVATE KEY-----/],
  ["a GitHub token", /\bgh[pousr]_[A-Za-z0-9]{36,}\b|\bgithub_pat_\w{40,}/],
  ["an AWS key", /\b(?:AKIA|ASIA)[A-Z0-9]{16}\b/],
  ["a Slack token", /\bxox[abeoprs]-[A-Za-z0-9-]{10,}/],
  ["a Google key", /\bAIza[\w-]{35}\b/],
  ["an npm token", /\bnpm_[A-Za-z0-9]{36}\b/],
  ["an API key", /\bsk[-_](?:live|test|ant|proj)[-_][\w-]{16,}/],
  ["a Cloudflare token", /\bcf(?:ut|at|k)_[A-Za-z0-9_-]{30,}/],
  ["a Telegram bot token", /(?<!\d)\d{8,10}:[\w-]{35}(?![\w-])/],
  ["a saved password", /\b(?:api[_-]?key|token|secret|password)\b["']?\s*[:=]\s*["'][A-Za-z0-9+/_=-]{24,}["']/i],
];
const FILES = /(?:^|\/)(?:\.dev\.vars|\.env(?:\.\w+)?|id_(?:rsa|ed25519)|[^/]+\.(?:pem|p12|pfx|key))$/;

/**
 * Reads the added lines of a diff. It never repeats the secret itself.
 * @param {string} diff
 */
export function secretsIn(diff) {
  /** @type {string[]} */
  const found = [];
  let file = "";
  for (const line of diff.split("\n")) {
    if (line.startsWith("+++ ")) {
      file = line.replace(/^\+\+\+ (?:b\/)?/, "").trim();
      if (FILES.test(file)) found.push(`${file}: files like this hold secrets, and stay out of the repository (CI-6)`);
    } else if (line.startsWith("+")) {
      for (const [kind, pattern] of KINDS)
        if (pattern.test(line)) found.push(`${file}: this looks like ${kind} (CI-6)`);
    }
  }
  return found;
}

if (isMain(import.meta.url)) {
  // Every commit is read, because a secret that a later commit removes is still in the history.
  const diff =
    process.argv[2] === "--staged"
      ? git("diff", "--cached", "--no-color", "--no-ext-diff", "-U0")
      : git("log", "-p", "-U0", "--no-color", "--no-ext-diff", "--format=", `${base()}..HEAD`);
  report([...new Set(secretsIn(diff))]);
}
