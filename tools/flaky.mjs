// Finds the tests that both passed and failed on the same commit in the last seven days of CI, and keeps one issue about them.
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { gh, isMain, lines, root } from "./lib.mjs";

/**
 * @typedef {import("./report.mjs").Failure} Failure
 * @typedef {{ number: number, passed: boolean, failures: Failure[] | null }} Attempt no failures, where the report is missing
 * @typedef {{ id: number, url: string, event: string, head: string, at: string, attempts: Attempt[] }} Run
 * @typedef {{ name: string, step: string, input?: string, seen: { run: number, at: string, url: string }[] }} Finding
 * @typedef {{ flaky: Finding[], inputs: Finding[], trouble: Finding[] }} Week
 */

const TITLE = "Flaky tests";

/** Whether a job passed in an attempt. A job that something else stopped didn't.
 * @param {Omit<Attempt, "number">} attempt @param {string | null} job */
const passedIn = ({ passed, failures }, job) =>
  passed || (failures !== null && !failures.some((one) => one.job === job || one.kind === "infrastructure"));

/** The most frequent first, and each one from old to new.
 * @param {Map<string, Finding>} list */
const sorted = (list) => {
  for (const { seen } of list.values()) seen.sort((a, b) => a.at.localeCompare(b.at));
  return [...list.values()].toSorted((a, b) => b.seen.length - a.seen.length);
};

/**
 * What the runs of a week say. Attempts of one run test the same commit. Runs of the same pull request may not, because
 * main can move between them. On main, the push and the weekly run do.
 * @param {Run[]} runs
 * @returns {Week}
 */
export function weekOf(runs) {
  /** @type {Record<keyof Week, Map<string, Finding>>} */
  const found = { flaky: new Map(), inputs: new Map(), trouble: new Map() };
  const same = Map.groupBy(runs, ({ id, event, head }) => (event === "pull_request" ? String(id) : head));
  for (const group of same.values()) {
    const attempts = group.flatMap(({ id, url, at, attempts: all }) =>
      all.map(({ number, passed, failures }) => ({
        passed,
        failures,
        seen: { run: id, at, url: `${url}/attempts/${number}` },
      })),
    );
    for (const { failures, seen } of attempts) {
      for (const { kind, step, job, tests, input } of failures ?? []) {
        const chance = kind === "flaky" || (kind === "test" && attempts.some((other) => passedIn(other, job)));
        const list =
          kind === "infrastructure" ? found.trouble : input ? found.inputs : chance ? found.flaky : undefined;
        for (const name of list ? (tests ?? [step]) : []) {
          const finding = list?.get(name) ?? { name, step, ...(input ? { input } : {}), seen: [] };
          finding.seen.push(seen);
          list?.set(name, finding);
        }
      }
    }
  }
  return { flaky: sorted(found.flaky), inputs: sorted(found.inputs), trouble: sorted(found.trouble) };
}

/** Text from a run, which can't end its place in a table.
 * @param {string} text */
const code = (text) => `\`${text.replace(/[`|\r\n]/g, " ")}\``;

/** @param {string} what @param {Finding[]} findings @param {number} runs */
const table = (what, findings, runs) =>
  [
    `| ${what} | Check | Runs that had it | First | Last | Links |`,
    "| --- | --- | --- | --- | --- | --- |",
    ...findings.map(({ name, step, seen }) =>
      [
        "",
        code(name),
        step,
        `${new Set(seen.map(({ run }) => run)).size} of ${runs}`,
        seen[0]?.at.slice(0, 10),
        seen.at(-1)?.at.slice(0, 10),
        // The newest ten. An issue has a limited length.
        seen
          .map(({ url }, at) => `[${at + 1}](${url})`)
          .slice(-10)
          .join(", "),
        "",
      ]
        .join(" | ")
        .trim(),
    ),
  ].join("\n");

/** @param {Run[]} runs @param {Week} week */
export function issueText(runs, { flaky, inputs, trouble }) {
  const missing = runs.filter(({ attempts }) => attempts.some(({ failures }) => failures === null)).length;
  return [
    `The workflow "Flaky tests" updates this text each week. It read ${runs.length} runs of CI from the last seven days. All of them ran on Linux. Runs from forks aren't read.`,
    ...(missing > 0
      ? [`${missing} failed run${missing === 1 ? "" : "s"} left no report, so nothing is known about them.`]
      : []),
    "## Passed and failed on the same commit",
    flaky.length > 0
      ? `${table("Test", flaky, runs.length)}\n\nRepair the cause, as [the recipe](../blob/main/docs/guides/recipes.md#repair-a-flaky-test) says.`
      : "Nothing to report.",
    ...(inputs.length > 0
      ? [
          "## Not flaky: a random test found a real failure",
          table("Test", inputs, runs.length),
          `Correct the code, and commit these lines in \`crates/core/tests/properties.proptest-regressions\`, so that each case runs every time:\n\n\`\`\`text\n${inputs.map(({ input = "" }) => input.replaceAll("`", "")).join("\n")}\n\`\`\``,
        ]
      : []),
    ...(trouble.length > 0
      ? ["## Not flaky: the machine or the network failed", table("Step", trouble, runs.length)]
      : []),
  ].join("\n\n");
}

/** What to do with the issue. Trouble with machines alone doesn't open one.
 * @param {{ number: number, state: string } | undefined} issue @param {Week} week
 * @returns {"none" | "open" | "reopen" | "update"} */
export function issueStep(issue, { flaky, inputs }) {
  const finding = flaky.length + inputs.length > 0;
  if (!issue) return finding ? "open" : "none";
  return finding && issue.state === "closed" ? "reopen" : "update";
}

/** The finished runs of CI since a day. Those that were cancelled say nothing, and a fork could send any report.
 * @param {string} since @param {string} folder
 * @returns {Run[]} */
function runsSince(since, folder) {
  const found = lines(
    gh(
      "api",
      "--paginate",
      `repos/{owner}/{repo}/actions/workflows/ci.yml/runs?status=completed&per_page=100&created=${encodeURIComponent(`>=${since}`)}`,
      "--jq",
      ".workflow_runs[] | select(.head_repository.id == .repository.id) | {id, url: .html_url, event, head: .head_sha, at: .created_at, conclusion, last: .run_attempt}",
    ),
  ).map((line) => /** @type {Omit<Run, "attempts"> & { conclusion: string, last: number }} */ (JSON.parse(line)));
  return found.flatMap(({ conclusion, last, ...run }) => {
    const conclusions = [
      ...Array.from({ length: last - 1 }, (_, at) =>
        gh("api", `repos/{owner}/{repo}/actions/runs/${run.id}/attempts/${at + 1}`, "--jq", ".conclusion"),
      ),
      conclusion,
    ];
    const reports = join(folder, String(run.id));
    if (conclusions.some((one) => one !== "success" && one !== "cancelled")) {
      try {
        gh("run", "download", String(run.id), "--pattern", "report-*", "--dir", reports);
      } catch (error) {
        console.error(`Run ${run.id}: ${String(error)}`); // the issue says that a report is missing
      }
    }
    const attempts = conclusions.flatMap((one, at) => {
      if (one === "cancelled") return [];
      if (one === "success") return [{ number: at + 1, passed: true, failures: [] }];
      const file = join(reports, `report-${at + 1}`, "report.json");
      const report = existsSync(file)
        ? /** @type {{ failures: Failure[] }} */ (JSON.parse(readFileSync(file, "utf8")))
        : { failures: null };
      return [{ number: at + 1, passed: false, failures: report.failures }];
    });
    return attempts.length > 0 ? [{ ...run, attempts }] : [];
  });
}

if (isMain(import.meta.url)) {
  const folder = join(root, "target", "flaky");
  rmSync(folder, { recursive: true, force: true });
  const runs = runsSince(new Date(Date.now() - 7 * 86_400_000).toISOString().slice(0, 19) + "Z", folder);
  const week = weekOf(runs);
  const text = issueText(runs, week);
  mkdirSync(join(root, ".logs"), { recursive: true });
  // The report of each later run of CI marks these.
  writeFileSync(join(root, ".logs", "flaky.json"), JSON.stringify(week.flaky.map(({ name }) => name)));
  writeFileSync(join(root, ".logs", "flaky.md"), `${text}\n`);
  if (process.argv[2] === "issue") {
    // Only this workflow writes as this user, so nobody else's issue with the same title is taken for it.
    const issue = /** @type {{ number: number, state: string, title: string }[]} */ (
      JSON.parse(gh("api", "repos/{owner}/{repo}/issues?creator=github-actions%5Bbot%5D&state=all&per_page=100"))
    ).find(({ title }) => title === TITLE);
    const step = issueStep(issue, week);
    if (step === "open")
      gh(
        "issue",
        "create",
        "--title",
        TITLE,
        "--body",
        text,
        "--label",
        "type: bug",
        "--label",
        "area: ci",
        "--label",
        "priority: P2",
      );
    if (issue && step === "reopen") gh("issue", "reopen", String(issue.number));
    if (issue) gh("issue", "edit", String(issue.number), "--body", text);
  } else console.log(text);
}
