// Merges the maintainer's own pull requests, one after the other or as a batch.
// Usage: land.mjs PR... | --batch [--dry-run] PR PR...
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { setTimeout as sleep } from "node:timers/promises";
import { protectedIn } from "./honesty.mjs";
import { gh, git, isMain, lines, root } from "./lib.mjs";
import { conflictsWithMain, reportOf } from "./report.mjs";

/**
 * @typedef {{ author: { login: string }, state: string, isDraft: boolean, baseRefName: string, headRefOid: string, mergeable: string }} Pull
 * @typedef {Pull & { number: number, title: string, body: string, headRefName: string, comments: { body: string }[] }} Whole
 * @typedef {{ name: string, bucket: string }} Shown a check, as `gh pr checks` shows it
 * @typedef {"merge" | "update" | "wait" | { stop: string, red?: boolean }} Step
 * @typedef {{ path: string, lines: number }} File
 * @typedef {{ pull: Whole, step: Step, threads: number, files: File[] }} Candidate
 * @typedef {{ number: number, state: string, headRefName: string }} Opened a batch's own pull request
 * @typedef {import("./report.mjs").Failure} Failure
 */

/**
 * The next step for a pull request. Only a green one that has everything from main is merged.
 * @param {Pull} pull
 * @param {{ owner: string, me: string, behind: number, checks: Shown[] }} now
 * @returns {Step}
 */
export function nextStep(pull, { owner, me, behind, checks }) {
  if (me !== owner) return { stop: `gh is signed in as ${me}, and only ${owner} merges` };
  if (pull.author.login !== owner) return { stop: `${owner} didn't write it` };
  if (pull.state !== "OPEN" || pull.isDraft || pull.baseRefName !== "main")
    return { stop: "it isn't an open pull request for main that is ready" };
  if (pull.mergeable === "CONFLICTING") return { stop: "it conflicts with main" };
  const red = checks.filter(({ bucket }) => bucket === "fail" || bucket === "cancel").map(({ name }) => name);
  if (red.length > 0) return { stop: `these checks failed: ${red.join(", ")}`, red: true };
  if (behind > 0) return "update";
  const green = checks.some(({ name, bucket }) => name === "passed" && bucket === "pass");
  return green && pull.mergeable === "MERGEABLE" && checks.every(({ bucket }) => bucket !== "pending")
    ? "merge"
    : "wait";
}

/** What lands alone, so that a person sees it by itself. A new source file counts as API until it is excepted here.
 * @type {[RegExp, string][]} */
const ALONE = [
  [/^\.github\//, "workflows or repository settings"],
  [
    /(^|\/)(Cargo\.(toml|lock)|package\.json|pnpm-[\w-]+\.yaml|mise\.(toml|lock))$|^\.devcontainer\//,
    "dependencies or lockfiles",
  ],
  [/^(CHANGELOG\.md|CITATION\.cff|tools\/release\.mjs)$/, "release files"],
  [
    /^(\.claude|\.clusterfuzzlite|tools\/hooks)\/|^(deny\.toml|budgets\.json|SECURITY\.md)$|^tools\/(commits|guard|honesty|land|secrets|supply)\.mjs$/,
    "security settings",
  ],
  [/^crates\/[^/]+\/src\/(?!(log|pager|telegram)\.rs$)|^docs\/guides\/(alerts|plan)\.md$/, "the public API"],
];
const MOST_LINES = 300;

/**
 * Why a pull request can't join a batch, or nothing if it can.
 * @param {Candidate} candidate
 * @param {Candidate[]} batch what is in it already
 */
function whyNot({ step, threads, files }, batch) {
  if (typeof step === "object") return step.stop;
  if (step !== "merge") return "its checks aren't green yet";
  if (threads > 0) return "it has review threads that aren't resolved";
  for (const [pattern, what] of ALONE) {
    const file = files.find(({ path }) => pattern.test(path));
    if (file) return `it changes ${what}: ${file.path}`;
  }
  const size = files.reduce((sum, file) => sum + file.lines, 0);
  if (size > MOST_LINES) return `it changes ${size} lines, and the most is ${MOST_LINES}`;
  for (const other of batch) {
    const same = other.files.find(({ path }) => files.some((file) => file.path === path));
    if (same) return `#${other.pull.number} changes ${same.path} too`;
  }
  return undefined;
}

/** Which pull requests land together, and why the others don't.
 * @param {Candidate[]} candidates */
export function planOf(candidates) {
  /** @type {Candidate[]} */
  const batch = [];
  /** @type {{ pr: number, why: string }[]} */
  const left = [];
  for (const candidate of candidates) {
    const why = whyNot(candidate, batch);
    if (why) left.push({ pr: candidate.pull.number, why });
    else batch.push(candidate);
  }
  return { batch, left };
}

/** CI broke by itself, or a test passed when it was repeated. That is no pull request's fault.
 * @param {Failure} failure */
const isChance = ({ kind }) => kind === "infrastructure" || kind === "flaky";

/**
 * What to try after a batch failed. The one at fault is left out if every failure is in a file that it changes.
 * @param {Candidate[]} batch
 * @param {Failure[]} failures
 * @returns {{ drop?: number, next: Candidate[][] }}
 */
export function afterFailure(batch, failures) {
  const found = new Set(
    failures
      .filter((failure) => !isChance(failure))
      .map(({ where }) => batch.find(({ files }) => files.some(({ path }) => path === where?.replace(/:\d+$/, "")))),
  );
  const [guilty] = found;
  if (guilty && found.size === 1)
    return { drop: guilty.pull.number, next: [batch.filter((candidate) => candidate !== guilty)] };
  const half = Math.ceil(batch.length / 2);
  return { next: [batch.slice(0, half), batch.slice(half)] };
}

/** The same pull requests at the same commits always get the same name. That is how a second run finds the first one's work.
 * @param {Candidate[]} batch */
export const branchOf = (batch) => {
  const heads = batch.map(({ pull }) => pull.headRefOid).join(" ");
  const numbers = batch.map(({ pull }) => pull.number).join("-");
  return `batch/${numbers}/${createHash("sha256").update(heads).digest("hex").slice(0, 8)}`;
};
/** @param {Opened} opened @param {number} pr */
const holds = ({ headRefName }, pr) => headRefName.split("/")[1]?.split("-").includes(String(pr)) ?? false;

/** The text without its comments. One that never closes goes on to the end, as on GitHub.
 * @param {string} text */
const withoutComments = (text) =>
  text
    .split("<!--")
    .map((part, at) => (at === 0 ? part : part.split("-->").slice(1).join("-->")))
    .join("");

/** The lines of a pull request's text that name its issues.
 * @param {string} body */
export const issueLines = (body) =>
  lines(withoutComments(body.replaceAll("\r", "")))
    .filter((line) => /#\d/.test(line) && /^\*\*Issue:\*\*|\b(close[sd]?|fix(e[sd])?|resolve[sd]?):? #\d/i.test(line))
    .map((line) => line.replaceAll("**", ""));

/** GitHub, with the login of whoever runs this. The tests use a pretend one. */
const github = {
  repository() {
    const { owner, mergeCommitAllowed } = /** @type {{ owner: { login: string }, mergeCommitAllowed: boolean }} */ (
      JSON.parse(gh("repo", "view", "--json", "owner,mergeCommitAllowed"))
    );
    return { owner: owner.login, me: gh("api", "user", "--jq", ".login"), mergeCommits: mergeCommitAllowed };
  },
  /** @param {number} pr */
  pull: (pr) =>
    /** @type {Whole} */ (
      JSON.parse(
        gh(
          "pr",
          "view",
          String(pr),
          "--json",
          "number,title,body,author,state,isDraft,baseRefName,headRefName,headRefOid,mergeable,comments",
        ),
      )
    ),
  /** @param {string} head */
  behind: (head) => Number(gh("api", `repos/{owner}/{repo}/compare/main...${head}`, "--jq", ".behind_by")),
  /** @param {number} pr */
  checks(pr) {
    // This command also fails while checks wait, and before there are any.
    const args = ["pr", "checks", String(pr), "--json", "name,bucket"];
    const shown = spawnSync("gh", args, { cwd: root, encoding: "utf8" });
    return /** @type {Shown[]} */ (JSON.parse(shown.stdout || "[]"));
  },
  /** How many review threads aren't resolved. More than one page counts as one of them.
   * @param {number} pr */
  threads: (pr) =>
    Number(
      gh(
        "api",
        "graphql",
        "-F",
        "owner={owner}",
        "-F",
        "repo={repo}",
        "-F",
        `pr=${pr}`,
        "-f",
        "query=query($owner:String!,$repo:String!,$pr:Int!){repository(owner:$owner,name:$repo){pullRequest(number:$pr){reviewThreads(first:100){nodes{isResolved} pageInfo{hasNextPage}}}}}",
        "--jq",
        ".data.repository.pullRequest.reviewThreads | ([.nodes[] | select(.isResolved | not)] | length) + (if .pageInfo.hasNextPage then 1 else 0 end)",
      ),
    ),
  /** @param {number} pr @param {string} head */
  update: (pr, head) =>
    gh("api", "-X", "PUT", `repos/{owner}/{repo}/pulls/${pr}/update-branch`, "-f", `expected_head_sha=${head}`),
  /** Refused if someone pushed after the checks were read.
   * @param {number} pr @param {string} head */
  merge: (pr, head) => gh("pr", "merge", String(pr), "--merge", "--match-head-commit", head),
  /** Batches that were opened before. A fork could use the same branch name, so its pull requests don't count.
   * shortcut: looks at the newest 100 pull requests. Raise it if a batch is ever finished later than that. */
  batches: () =>
    /** @type {Opened[]} */ (
      /** @type {(Opened & { isCrossRepository: boolean })[]} */ (
        JSON.parse(
          gh("pr", "list", "--state", "all", "--limit", "100", "--json", "number,state,headRefName,isCrossRepository"),
        )
      ).filter(({ headRefName, isCrossRepository }) => headRefName.startsWith("batch/") && !isCrossRepository)
    ),
  /** @param {string} branch @param {string} title @param {string} body */
  open: (branch, title, body) =>
    Number(gh("pr", "create", "--base", "main", "--head", branch, "--title", title, "--body", body).match(/\d+$/)?.[0]),
  /** @param {number} pr @param {string} text */
  comment: (pr, text) => gh("pr", "comment", String(pr), "--body", text),
  /** @param {number} pr */
  close: (pr) => gh("pr", "close", String(pr)),
  /** @param {number} pr */
  failures: (pr) => reportOf(pr).failures,
};

/** @typedef {{ hub: typeof github, git: (...args: string[]) => string, wait: (ms: number) => Promise<unknown>, say: (text: string) => void }} Tools */

/**
 * Merges one pull request once it is green with everything from main. A batch gets main once, is given up only when all
 * its checks have ended, and is looked at again before it merges.
 * @param {number} pr
 * @param {Tools} tools
 * @param {() => void} [lookAgain] only for a batch: throws if something in it changed
 */
async function land(pr, { hub, wait }, lookAgain) {
  const { owner, me } = hub.repository();
  let updated = "";
  // Two hours at most. A run of CI takes a quarter of one.
  for (let turn = 0; turn < 240; turn += 1) {
    if (turn > 0) await wait(30_000);
    const pull = hub.pull(pr);
    if (pull.headRefOid === updated) continue; // GitHub hasn't added main yet
    const checks = hub.checks(pr);
    const step = nextStep(pull, { owner, me, behind: hub.behind(pull.headRefOid), checks });
    if (typeof step === "object") {
      if (lookAgain && step.red && checks.some(({ bucket }) => bucket === "pending")) continue;
      throw new Error(step.stop, { cause: step });
    }
    if (step === "update") {
      if (lookAgain && updated) throw new Error("main moved twice. Run this again when nobody else merges");
      hub.update(pr, pull.headRefOid);
      updated = pull.headRefOid;
    }
    if (step === "merge") {
      if (lookAgain) {
        lookAgain();
        // That took a while, and main may have moved.
        if (hub.behind(pull.headRefOid) > 0) continue;
      }
      hub.merge(pr, pull.headRefOid);
      return;
    }
  }
  throw new Error("CI didn't end within two hours");
}

/** Gets main, and the commits of these pull requests, also from a fork.
 * @param {number[]} prs @param {Tools} tools */
const fetch = (prs, { git: run }) =>
  run("fetch", "--quiet", "origin", "main", ...prs.map((pr) => `refs/pull/${pr}/head`));

/** @param {number} pr @param {ReturnType<typeof github.repository>} repository @param {Tools} tools
 * @returns {Candidate} */
function candidateOf(pr, { owner, me }, { hub, git: run }) {
  const pull = hub.pull(pr);
  // Git lists every file, and both names of a renamed one. GitHub does neither.
  const files = run("diff", "--numstat", "--no-renames", "-z", `origin/main...${pull.headRefOid}`)
    .split("\0")
    .filter(Boolean)
    .map((line) => {
      const [added, removed, ...path] = line.split("\t");
      // A binary file has "-" instead of numbers.
      return { path: path.join("\t"), lines: (Number(added) || 0) + (Number(removed) || 0) };
    });
  // The batch adds main and is tested with it, so this one doesn't have to be up to date.
  const mergeable = conflictsWithMain(pull.headRefOid, run) ? "CONFLICTING" : "MERGEABLE";
  const step = nextStep({ ...pull, mergeable }, { owner, me, behind: 0, checks: hub.checks(pr) });
  return { pull, step, threads: hub.threads(pr), files };
}

/** One merge commit for each pull request on top of main, without touching the files in this folder.
 * @param {Candidate[]} batch @param {Tools["git"]} run */
function build(batch, run) {
  const signer = run("var", "GIT_COMMITTER_IDENT").replace(/ \d+ [+-]\d+$/, "");
  const signing = run("config", "--type=bool", "--default=false", "--get", "commit.gpgsign") === "true" ? ["-S"] : [];
  return batch.reduce(
    (at, { pull: { number, title, body, headRefName, headRefOid } }) => {
      const tree = run("merge-tree", "--write-tree", at, headRefOid);
      const message = [
        `Merge pull request #${number} from ${headRefName}`,
        title,
        ...issueLines(body),
        `Signed-off-by: ${signer}`,
      ].join("\n\n");
      return run("commit-tree", ...signing, tree, "-p", at, "-p", headRefOid, "-m", message);
    },
    run("rev-parse", "origin/main"),
  );
}

/** @param {Candidate[]} batch */
const describe = (batch) => `## Summary

**Change:** Lands these pull requests together, each with its own merge commit:

${batch.map(({ pull }) => [`- #${pull.number} ${pull.title}`, ...issueLines(pull.body).map((line) => `  - ${line}`)].join("\n")).join("\n")}

**Reason:** The full checks run once for all of them.
**Issue:** listed above

**Protected paths changed:** ${protectedIn(batch.flatMap(({ files }) => files.map(({ path }) => path))).join(", ") || "none"}
**Contracts changed:** none

## Evidence

Each one was green by itself. The checks of this pull request test them together. Made by \`mise run land -- --batch\`.
`;

/** Whether main has the latest commit of a pull request.
 * @param {number} pr @param {Tools} tools */
function onMain(pr, { hub, git: run }) {
  try {
    run("merge-base", "--is-ancestor", hub.pull(pr).headRefOid, "origin/main");
    return true;
  } catch (error) {
    if (/** @type {{ status?: number }} */ (error).status === 1) return false;
    throw error;
  }
}

/** Says where a pull request landed. GitHub marks it as merged by itself, a moment after main has its commits. If it
 * doesn't, this closes it.
 * @param {number} pr @param {number} batch @param {Tools} tools */
async function settle(pr, batch, { hub, wait, say }) {
  for (let turn = 0; turn < 10 && hub.pull(pr).state === "OPEN"; turn += 1) await wait(6_000);
  const { state, comments } = hub.pull(pr);
  const text = `Landed in #${batch}`;
  if (!comments.some(({ body }) => body === text)) hub.comment(pr, text);
  if (state === "OPEN") hub.close(pr);
  say(`${pr} landed in #${batch}`);
}

/** The report of a batch that failed. It is there a moment after the last check ends.
 * @param {number} pr @param {Tools} tools */
async function failuresOf(pr, { hub, wait, say }) {
  for (let turn = 0; ; turn += 1) {
    try {
      return hub.failures(pr);
    } catch (error) {
      if (turn < 10) await wait(6_000);
      else {
        say(`#${pr} has no report: ${error instanceof Error ? error.message : String(error)}`);
        return [];
      }
    }
  }
}

/**
 * Lands a batch through its own pull request. If its checks fail, closes that and gives the failures.
 * @param {Candidate[]} batch @param {ReturnType<typeof github.repository>} repository @param {Tools} tools
 * @returns {Promise<Failure[] | undefined>}
 */
async function landTogether(batch, repository, tools) {
  const { hub, git: run, say } = tools;
  const branch = branchOf(batch);
  const numbers = batch.map(({ pull }) => pull.number);
  const before = hub.batches();
  let opened = before.find(({ headRefName }) => headRefName === branch);
  if (!opened) {
    for (const { number } of before.filter((old) => old.state === "OPEN" && numbers.some((pr) => holds(old, pr)))) {
      hub.comment(number, "Its pull requests changed, so a new batch replaces it");
      hub.close(number);
    }
    // An earlier run may have stopped between these two steps.
    if (!run("ls-remote", "origin", `refs/heads/${branch}`))
      run("push", "--quiet", "origin", `${build(batch, run)}:refs/heads/${branch}`);
    const names = numbers.map((pr) => `#${pr}`).join(", ");
    opened = {
      number: hub.open(branch, `chore: land ${names} together`, describe(batch)),
      state: "OPEN",
      headRefName: branch,
    };
  }
  const { number, state } = opened;
  say(`#${number} holds ${numbers.join(", ")}`);
  if (state === "CLOSED") return failuresOf(number, tools);
  if (state === "OPEN") {
    try {
      await land(number, tools, () => {
        fetch(numbers, tools);
        const now = batch.map(({ pull }) => candidateOf(pull.number, repository, tools));
        const { left } = planOf(now);
        if (left.length > 0 || branchOf(now) !== branch)
          throw new Error(`its pull requests changed while it was tested. Run this again`);
      });
    } catch (error) {
      const { message, cause } = /** @type {Error & { cause?: { red?: boolean } }} */ (error);
      if (!cause?.red) throw new Error(`#${number}: ${message}`, { cause: error });
      const failures = await failuresOf(number, tools);
      if (failures.length > 0 && failures.every(isChance))
        throw new Error(
          `#${number}: CI failed, but no pull request is at fault. Read: mise run explain -- ${number}. Repeat its failed jobs, then run this again`,
          { cause: error },
        );
      hub.comment(number, `Not merged: ${message}`);
      hub.close(number);
      return failures;
    }
  }
  fetch(numbers, tools);
  for (const pr of numbers) {
    if (!onMain(pr, tools))
      throw new Error(`#${number} is merged, but main doesn't have the latest commit of ${pr}, so that stays open`);
    await settle(pr, number, tools);
  }
  return undefined;
}

/**
 * Lands several pull requests with one run of CI. Everything it needs to go on after a stop is on GitHub.
 * @param {number[]} given
 * @param {boolean} dry only says what would happen
 * @param {Tools} tools
 * @returns {Promise<boolean>} whether everything that joined the batch landed
 */
export async function landBatch(given, dry, tools) {
  const { hub, say } = tools;
  const repository = hub.repository();
  if (!repository.mergeCommits)
    throw new Error("This repository doesn't allow merge commits, and any other way would hide the separate changes");
  const merged = hub.batches().filter(({ state }) => state === "MERGED");
  /** @type {Candidate[]} */
  const candidates = [];
  fetch(given, tools);
  for (const pr of given) {
    const landed = merged.find((batch) => holds(batch, pr));
    if (!landed || !onMain(pr, tools)) candidates.push(candidateOf(pr, repository, tools));
    else if (dry) say(`${pr} landed in #${landed.number}`);
    else await settle(pr, landed.number, tools);
  }
  if (candidates.length === 0) return true;
  const { batch, left } = planOf(candidates);
  for (const { pr, why } of left) say(`Left out ${pr}: ${why}`);
  if (batch.length < 2) {
    const [only] = batch;
    throw new Error(`A batch needs two${only ? `. Land this one with: mise run land -- ${only.pull.number}` : ""}`);
  }
  say(`The batch: ${batch.map(({ pull }) => `${pull.number} (${pull.title})`).join(", ")}`);
  if (dry) {
    say(`It would use the branch ${branchOf(batch)}. Nothing was changed`);
    return true;
  }

  let all = true;
  let failed = 0;
  const waiting = [batch];
  for (let next = waiting.shift(); next; next = waiting.shift()) {
    if (next.length > 1 && failed < 2) {
      const failures = await landTogether(next, repository, tools);
      if (!failures) continue;
      failed += 1;
      const { drop, next: smaller } = afterFailure(next, failures);
      if (drop) {
        say(`Left out ${drop}: every failure is in a file that it changes`);
        all = false;
      }
      waiting.unshift(...smaller);
      continue;
    }
    for (const { pull } of next) {
      try {
        await land(pull.number, tools);
        say(`Merged ${pull.number}`);
      } catch (error) {
        say(`Left out ${pull.number}: ${error instanceof Error ? error.message : String(error)}`);
        all = false;
      }
    }
  }
  return all;
}

if (isMain(import.meta.url)) {
  const args = process.argv.slice(2);
  const [batch, dry] = ["--batch", "--dry-run"].map((flag) => args.includes(flag));
  const given = args.filter((arg) => !["--batch", "--dry-run"].includes(arg));
  const wrong = given.length === 0 || given.some((pr) => !/^\d+$/.test(pr)) || new Set(given).size < given.length;
  if (wrong || (batch ? given.length < 2 || given.length > 5 : dry)) {
    console.error("Usage: land.mjs PR... | --batch [--dry-run] PR PR... (2 to 5)");
    process.exit(2);
  }
  const tools = { hub: github, git, wait: sleep, say: console.log };
  if (batch) {
    try {
      if (!(await landBatch(given.map(Number), dry === true, tools))) process.exitCode = 1;
    } catch (error) {
      console.error(`Stopped: ${error instanceof Error ? error.message : String(error)}`);
      process.exitCode = 1;
    }
  } else {
    for (const [at, pr] of given.entries()) {
      try {
        await land(Number(pr), tools);
        console.log(`Merged ${pr}`);
      } catch (error) {
        const left = given.slice(at + 1);
        console.error(`Stopped at ${pr}: ${error instanceof Error ? error.message : String(error)}`);
        if (left.length > 0) console.error(`Not tried: ${left.join(", ")}`);
        process.exit(1);
      }
    }
  }
}
