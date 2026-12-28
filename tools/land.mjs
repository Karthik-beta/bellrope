// Merges the maintainer's own pull requests one after the other. Usage: land.mjs PR...
import { spawnSync } from "node:child_process";
import { setTimeout as sleep } from "node:timers/promises";
import { gh, isMain, root } from "./lib.mjs";

/**
 * @typedef {{ author: { login: string }, state: string, isDraft: boolean, baseRefName: string, headRefOid: string, mergeable: string }} Pull
 * @typedef {{ name: string, bucket: string }} Shown a check, as `gh pr checks` shows it
 */

/**
 * The next step for a pull request. Only a green one that has everything from main is merged.
 * @param {Pull} pull
 * @param {{ owner: string, me: string, behind: number, checks: Shown[] }} now
 * @returns {"merge" | "update" | "wait" | { stop: string }}
 */
export function nextStep(pull, { owner, me, behind, checks }) {
  if (me !== owner) return { stop: `gh is signed in as ${me}, and only ${owner} merges` };
  if (pull.author.login !== owner) return { stop: `${owner} didn't write it` };
  if (pull.state !== "OPEN" || pull.isDraft || pull.baseRefName !== "main")
    return { stop: "it isn't an open pull request for main that is ready" };
  if (pull.mergeable === "CONFLICTING") return { stop: "it conflicts with main" };
  const red = checks.filter(({ bucket }) => bucket === "fail" || bucket === "cancel").map(({ name }) => name);
  if (red.length > 0) return { stop: `these checks failed: ${red.join(", ")}` };
  if (behind > 0) return "update";
  const green = checks.some(({ name, bucket }) => name === "passed" && bucket === "pass");
  return green && pull.mergeable === "MERGEABLE" && checks.every(({ bucket }) => bucket !== "pending")
    ? "merge"
    : "wait";
}

/** @param {string} pr */
async function land(pr) {
  const owner = /** @type {{ owner: { login: string } }} */ (JSON.parse(gh("repo", "view", "--json", "owner"))).owner
    .login;
  const me = gh("api", "user", "--jq", ".login");
  let updated = "";
  // Two hours at most. A run of CI takes a quarter of one.
  for (let turn = 0; turn < 240; turn += 1) {
    if (turn > 0) await sleep(30_000);
    const pull = /** @type {Pull} */ (
      JSON.parse(gh("pr", "view", pr, "--json", "author,state,isDraft,baseRefName,headRefOid,mergeable"))
    );
    if (pull.headRefOid === updated) continue; // GitHub hasn't added main yet
    const behind = Number(gh("api", `repos/{owner}/{repo}/compare/main...${pull.headRefOid}`, "--jq", ".behind_by"));
    // This command also fails while checks wait, and before there are any.
    const shown = spawnSync("gh", ["pr", "checks", pr, "--json", "name,bucket"], { cwd: root, encoding: "utf8" });
    const checks = /** @type {Shown[]} */ (JSON.parse(shown.stdout || "[]"));
    const step = nextStep(pull, { owner, me, behind, checks });
    if (typeof step === "object") throw new Error(step.stop);
    if (step === "update") {
      gh(
        "api",
        "-X",
        "PUT",
        `repos/{owner}/{repo}/pulls/${pr}/update-branch`,
        "-f",
        `expected_head_sha=${pull.headRefOid}`,
      );
      updated = pull.headRefOid;
    }
    if (step === "merge") {
      // Refused if someone pushed after the checks were read.
      gh("pr", "merge", pr, "--merge", "--match-head-commit", pull.headRefOid);
      return;
    }
  }
  throw new Error("CI didn't end within two hours");
}

if (isMain(import.meta.url)) {
  const given = process.argv.slice(2);
  if (given.length === 0 || given.some((pr) => !/^\d+$/.test(pr))) {
    console.error("Usage: land.mjs PR...");
    process.exit(2);
  }
  for (const [at, pr] of given.entries()) {
    try {
      await land(pr);
      console.log(`Merged ${pr}`);
    } catch (error) {
      const left = given.slice(at + 1);
      console.error(`Stopped at ${pr}: ${error instanceof Error ? error.message : String(error)}`);
      if (left.length > 0) console.error(`Not tried: ${left.join(", ")}`);
      process.exit(1);
    }
  }
}
