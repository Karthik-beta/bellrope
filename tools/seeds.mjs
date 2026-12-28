// Runs the simulator of the whole pager with other seeds every night (SIM-3), and keeps one issue about seeds that fail.
// Usage: seeds.mjs [MINUTES], or seeds.mjs issue to open or update the issue with what the last run found
import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { isMain, keepIssue, report, root } from "./lib.mjs";

const TITLE = "The simulator found a failing seed";
const FOUND = join(root, ".logs", "seeds.md");
/** GitHub allows 65,536 characters in an issue, and one night can find four seeds. */
const [MOST, MOST_FOR_ONE] = [60_000, 12_000];

/** The seeds that failed, in the output of the tests.
 * @param {string} output */
export const failedSeeds = (output) => [
  ...new Set([...output.matchAll(/^seed (\d+), commit/gm)].map(([, seed = ""]) => seed)),
];

/** What the issue says about one seed: the rule it breaks, and the shortest run that breaks it.
 * @param {string} seed @param {string} output of the command that cuts it down */
export function seedText(seed, output) {
  const start = output.search(/^cut down from /m);
  const end = output.slice(start).search(/^(note: run with|failures:|test result:)/m);
  const short = start < 0 ? output.slice(-MOST_FOR_ONE) : output.slice(start, end < 0 ? undefined : start + end);
  const text = short.length > MOST_FOR_ONE ? `${short.slice(0, MOST_FOR_ONE)}\n(more in the run)` : short;
  return `### Seed ${seed}\n\n\`\`\`text\n${text.replaceAll("`", "'").trim()}\n\`\`\`\n\nSee it again on the same commit: \`BELLROPE_SEED=${seed} cargo test -p bellrope-cloudflare --test whole_pager one_seed\``;
}

/** The text of the issue: this night first, and the earlier ones since it was opened, as many as fit.
 * @param {{ state: string, body?: string | null } | undefined} issue @param {string} night */
export function issueBody(issue, night) {
  const intro =
    "The nightly run of the whole pager's simulator found a broken rule. Correct the cause, and keep the short run as a test, as [the recipe](../blob/main/docs/guides/recipes.md#keep-a-failing-input) says.";
  const older = issue?.state === "open" ? (issue.body ?? "").split(/^(?=## Night of )/m).slice(1) : [];
  const nights = [`${night.trim()}\n`, ...older.map((text) => `${text.trim()}\n`)];
  while (nights.length > 1 && nights.join("\n").length + intro.length > MOST) nights.pop();
  return [`${intro}\n`, ...nights].join("\n");
}

/** @param {string} test @param {NodeJS.ProcessEnv} env */
function simulate(test, env) {
  const run = spawnSync(
    "cargo",
    ["test", "--release", "--locked", "-p", "bellrope-cloudflare", "--test", "whole_pager", test, "--", "--nocapture"],
    { cwd: root, encoding: "utf8", maxBuffer: 1 << 28, env: { ...process.env, ...env } },
  );
  return { failed: run.status !== 0, output: run.stdout + run.stderr };
}

if (isMain(import.meta.url)) {
  if (process.argv[2] === "issue") {
    const { GITHUB_SERVER_URL: server, GITHUB_REPOSITORY: repository, GITHUB_RUN_ID: id } = process.env;
    const night = `## Night of ${new Date().toISOString().slice(0, 10)}\n\n[The run](${server}/${repository}/actions/runs/${id})\n\n${readFileSync(FOUND, "utf8")}`;
    keepIssue(
      TITLE,
      ["type: bug", "area: cloudflare", "priority: P1"],
      (issue) => (issue ? (issue.state === "closed" ? "reopen" : "update") : "open"),
      (issue) => issueBody(issue, night),
    );
  } else {
    const minutes = process.argv[2] ?? "60";
    // Room for a billion seeds each night, so no seed comes twice.
    const from = `${Number(process.env.GITHUB_RUN_NUMBER ?? Math.floor(Date.now() / 86_400_000))}000000000`;
    rmSync(FOUND, { force: true });
    const { failed, output } = simulate("the_whole", { BELLROPE_PAGER_FROM: from, BELLROPE_PAGER_MINUTES: minutes });
    console.log(output);
    const seeds = failedSeeds(output);
    const texts = seeds.map((seed) => {
      const { output: short } = simulate("one_seed", { BELLROPE_SEED: seed });
      console.log(short);
      return seedText(seed, short);
    });
    if (texts.length > 0) {
      mkdirSync(join(root, ".logs"), { recursive: true });
      writeFileSync(FOUND, `${texts.join("\n\n")}\n`);
    }
    report(failed ? [`Failing seeds: ${seeds.join(", ") || "none, so something else is wrong"}`] : []);
  }
}
