// Fails a pull request that changes who is contacted or how an alert ends, without saying so (SIM-7). It runs the same
// seeds of the simulator on the base and on this change, both times with this change's simulator. It compares simulated
// histories, so it proves nothing about what no seed reaches. CI sets PR_BODY to the pull request's text.
// Usage: behaviour.mjs [--seed N]. --seed shows what happens with one seed on both sides.
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { base, changedFiles, git, isMain, read, root } from "./lib.mjs";

/** The files that can change what the pager does. */
export const BEHAVIOUR = /^(crates\/(core\/|cloudflare\/(src\/|Cargo\.toml))|Cargo\.)/;
const SIMULATOR = ["crates/cloudflare/tests/whole_pager.rs", "crates/cloudflare/tests/cloud"];
const EXPORT = "crates/cloudflare/tests/cloud/history.rs";
const FORMAT = 1;
const SEEDS = 10_000;
/** Where requirements have their codes. */
const REQUIREMENTS = ["docs/prd.md", "docs/engine.md", "docs/first-version.md"];
const KINDS = /** @type {const} */ (["who is contacted", "how an alert ends", "only the timing", "rows written"]);

/**
 * @typedef {{ contacts: [number, string, number][], end: string, pressed: number[] }} Alert a contact is the chat, "round/step" or "last", and the time
 * @typedef {{ seed: number, rows: number, alerts: Record<string, Alert> }} History
 * @typedef {{ seed: number, alert: string, before: string, after: string }} Example
 * @typedef {{ seeds: number, changed: number, kinds: Partial<Record<typeof KINDS[number], { count: number, calm: number, example: Example }>> }} Difference `calm` counts the seeds without faults, which are the even ones
 */

/**
 * The histories of one side. Anything missing or unknown is an error, so that it is never read as no change.
 * @param {string} text
 * @param {number} from
 * @param {number} seeds
 * @returns {History[]}
 */
export function parse(text, from, seeds) {
  const [head = "", ...rest] = text.trimEnd().split("\n");
  const header = /** @type {{ format?: number, seeds?: number }} */ (JSON.parse(head || "{}"));
  if (header.format !== FORMAT) throw new Error(`its history has format ${header.format}, not ${FORMAT}`);
  const found = new Map(rest.map((line) => /** @type {History} */ (JSON.parse(line))).map((one) => [one.seed, one]));
  return Array.from({ length: seeds - from }, (_, at) => {
    const history = found.get(from + at);
    if (!history) throw new Error(`seed ${from + at} is missing`);
    return history;
  });
}

/** @param {Alert | undefined} alert
 * @param {boolean} timed */
const contacted = (alert, timed) =>
  (alert?.contacts ?? [])
    // Messages that leave side by side can swap places. The step says the order.
    .toSorted(([chat, place], [other, next]) => place.localeCompare(next) || chat - other)
    .map(([chat, place, at]) => {
      const what = place === "last" ? "the last message" : `round/step ${place}`;
      return `${chat} (${what}${timed ? ` at ${at / 1000} s` : ""})`;
    })
    .join(", ") || "nobody";

/** @param {Alert | undefined} alert */
const ending = (alert) =>
  alert
    ? `${alert.end}${alert.pressed.length > 0 ? `, ended by a button in round ${alert.pressed.join(" and ")}` : ""}`
    : "no such alert";

/** @type {Record<typeof KINDS[number], (alert: Alert | undefined) => string>} */
const SHOWN = {
  "who is contacted": (alert) => contacted(alert, false),
  "how an alert ends": ending,
  "only the timing": (alert) => contacted(alert, true),
  "rows written": () => "",
};

/**
 * @param {History[]} before
 * @param {History[]} after the same seeds in the same order
 * @returns {Difference}
 */
export function compare(before, after) {
  /** @type {Difference} */
  const difference = { seeds: before.length, changed: 0, kinds: {} };
  /** The smallest has no faults if one can be, then the fewest alerts and contacts. */
  const sizes = new Map();
  before.forEach((old, at) => {
    const now = /** @type {History} */ (after[at]);
    const keys = [...new Set([...Object.keys(old.alerts), ...Object.keys(now.alerts)])].toSorted();
    const calm = old.seed % 2 === 0;
    const size =
      (calm ? 0 : 1e9) +
      keys.length * 1000 +
      keys.reduce((sum, key) => sum + (old.alerts[key]?.contacts.length ?? 0), 0);
    /** @type {[typeof KINDS[number], string, string, string][]} */
    const found = [];
    for (const kind of KINDS.slice(0, 3)) {
      // Another person or end changes the times as well, which says nothing new.
      if (kind === "only the timing" && found.length > 0) break;
      const show = SHOWN[kind];
      const key = keys.find((one) => show(old.alerts[one]) !== show(now.alerts[one]));
      if (key !== undefined) found.push([kind, key, show(old.alerts[key]), show(now.alerts[key])]);
    }
    if (old.rows !== now.rows) found.push(["rows written", "all", String(old.rows), String(now.rows)]);
    if (found.length === 0) return;
    difference.changed += 1;
    for (const [kind, alert, from, to] of found) {
      const entry = (difference.kinds[kind] ??= {
        count: 0,
        calm: 0,
        example: { seed: 0, alert: "", before: "", after: "" },
      });
      entry.count += 1;
      entry.calm += Number(calm);
      if (size < (sizes.get(kind) ?? Infinity)) {
        sizes.set(kind, size);
        entry.example = { seed: old.seed, alert, before: from, after: to };
      }
    }
  });
  return difference;
}

/**
 * The requirement that a pull request's text names for a change. The text is only read, never run.
 * @param {string} body
 * @param {string} requirements the documents that list the codes
 * @returns {{ said: boolean, requirement: string | undefined }}
 */
export function statement(body, requirements) {
  // Without comments, and an open one hides the rest, as on GitHub.
  const line = body
    .split("<!--")
    .map((part, at) => (at === 0 ? part : part.split("-->").slice(1).join("-->")))
    .join("")
    .replaceAll("*", "")
    .match(/^[ \t]*Behaviour changed:[ \t]*(\S.*)$/im)?.[1];
  const codes = line?.match(/\b[A-Z]{2,5}-\d+\b/g) ?? [];
  return {
    said: line !== undefined,
    requirement: codes.find((code) => new RegExp(`\\b${code}\\b`).test(requirements)),
  };
}

/** @param {number} number */
const count = (number) => number.toLocaleString("en-US");

const ADD =
  "add this line to the pull request's text, with the requirement that asks for the change, and push a commit (running the job again keeps the old text):\nBehaviour changed: ENG-4";

/** @param {string} text */
const cut = (text) => (text.length > 300 ? `${text.slice(0, 300)} ...` : text);

/**
 * What to say, and whether it fails.
 * @param {Difference | { reason: string }} result
 * @param {ReturnType<typeof statement>} said
 * @returns {{ failed: boolean, headline: string, text: string }}
 */
export function verdict(result, said) {
  if ("reason" in result) {
    const headline = `Not comparable, so nothing was compared: ${result.reason}`;
    // It fails, because otherwise a change that can't be compared would pass with any change in it.
    const next = said.said
      ? 'The pull request\'s text has a line "Behaviour changed:", so its author answers for this.'
      : `Say what you expect to change: ${ADD}\nIf nothing should change, write: Behaviour changed: none`;
    return { failed: !said.said, headline, text: `${headline}\n${next}` };
  }
  const headline = `${count(result.changed)} of ${count(result.seeds)} histories changed`;
  const parts = KINDS.flatMap((kind) => {
    const found = result.kinds[kind];
    if (!found) return [];
    const { seed, alert, before, after } = found.example;
    return [
      `${kind}: ${count(found.count)}, ${count(found.calm)} of them without faults. Smallest: seed ${seed}, ${alert === "all" ? "all alerts" : alert}\n  base: ${cut(before)}\n  now:  ${cut(after)}\n  See it: mise exec -- node tools/behaviour.mjs --seed ${seed}`,
    ];
  });
  const contacts = result.kinds["who is contacted"];
  const ends = result.kinds["how an alert ends"];
  const serious = Boolean(contacts ?? ends);
  if (serious && !contacts?.calm && !ends?.calm)
    parts.push(
      "Without faults, nobody else is contacted and no alert ends in another way. One more write or wait can do this, because it can fail.",
    );
  const failed = serious && !said.requirement;
  const last = !serious
    ? result.changed > 0
      ? "Nobody else is contacted, and no alert ends in another way. This is only a report."
      : ""
    : failed
      ? `This changes who is contacted or how an alert ends. If you didn't mean to, correct the code. If you did, ${ADD}`
      : `The pull request's text says that this is intended (${said.requirement}).`;
  return { failed, headline, text: [headline, ...parts, last].filter(Boolean).join("\n") };
}

/**
 * Builds and runs the simulator of one copy of the project.
 * @param {string} folder
 * @param {Record<string, string>} env
 */
function run(folder, env) {
  const done = spawnSync(
    "cargo",
    "test --locked --release -p bellrope-cloudflare --test whole_pager history_of_every_seed -- --exact".split(" "),
    {
      cwd: folder,
      encoding: "utf8",
      maxBuffer: 1 << 28,
      // The release settings of the Worker take much longer to build, and change nothing here.
      env: {
        ...process.env,
        CARGO_PROFILE_RELEASE_LTO: "false",
        CARGO_PROFILE_RELEASE_CODEGEN_UNITS: "16",
        CARGO_PROFILE_RELEASE_OPT_LEVEL: "3",
        ...env,
      },
    },
  );
  if (done.status !== 0) {
    console.error(`${done.stderr ?? ""}${done.stdout ?? ""}`.split("\n").slice(-20).join("\n"));
    throw new Error("its build or its run failed, see the log above");
  }
}

/**
 * The histories of both sides for these seeds.
 * @param {string} from the base
 * @param {number} first
 * @param {number} seeds
 * @returns {[History[], History[]]}
 */
function histories(from, first, seeds) {
  const work = join(root, "target", "behaviour");
  const old = join(work, "base");
  rmSync(old, { recursive: true, force: true });
  mkdirSync(old, { recursive: true });
  git("archive", "--format=tar", `--output=${join(work, "base.tar")}`, from);
  // -m gives the files the time of now, so that cargo never takes an older build for them.
  const unpacked = spawnSync("tar", ["-xmf", "../base.tar"], { cwd: old, encoding: "utf8" });
  if (unpacked.status !== 0) throw new Error(`the base can't be unpacked: ${unpacked.stderr}`);
  if (!existsSync(join(old, EXPORT))) throw new Error("the base has no simulator that writes histories");
  // One simulator for both sides. Otherwise the same seed could mean something else.
  for (const path of SIMULATOR) {
    rmSync(join(old, path), { recursive: true, force: true });
    cpSync(join(root, path), join(old, path), { recursive: true });
  }
  const side = (
    /** @type {string} */ name,
    /** @type {string} */ folder,
    /** @type {Record<string, string>} */ env,
  ) => {
    const file = join(work, `${name}.jsonl`);
    rmSync(file, { force: true });
    try {
      run(folder, {
        ...env,
        BELLROPE_HISTORY: file,
        BELLROPE_HISTORY_FROM: String(first),
        BELLROPE_HISTORY_SEEDS: String(seeds),
      });
      return parse(readFileSync(file, "utf8"), first, seeds);
    } catch (error) {
      throw new Error(`${name}: ${error instanceof Error ? error.message : String(error)}`, { cause: error });
    }
  };
  // A target folder of its own, so that neither side can run what the other built.
  return [side("the base", old, { CARGO_TARGET_DIR: join(work, "base-target") }), side("this change", root, {})];
}

/** @param {string[]} args */
function main(args) {
  const from = base();
  if (args[0] === "--seed" && /^\d+$/.test(args[1] ?? "")) {
    const seed = Number(args[1]);
    const [[before], [after]] = histories(from, seed, seed + 1);
    console.log(`base: ${JSON.stringify(before, null, 1)}\nnow: ${JSON.stringify(after, null, 1)}`);
    return;
  }
  const body = process.env.PR_BODY;
  // CI also runs every check on main and each week, where there is no pull request to fail.
  const nothing =
    process.env.CHECK_ALL === "true" && body === undefined
      ? "this isn't a pull request"
      : !changedFiles(from).some((file) => BEHAVIOUR.test(file))
        ? "no file of the core or the adapter differs from the base"
        : "";
  /** @type {ReturnType<typeof verdict>} */
  let said;
  if (nothing) {
    said = { failed: false, headline: `Nothing compared: ${nothing}`, text: `Nothing compared: ${nothing}` };
  } else {
    const seeds = Number(process.env.BELLROPE_COMPARE_SEEDS ?? SEEDS);
    /** @type {Parameters<typeof verdict>[0]} */
    let result;
    try {
      result = compare(...histories(from, 0, seeds));
    } catch (error) {
      result = { reason: error instanceof Error ? error.message : String(error) };
    }
    const documents = REQUIREMENTS.filter((file) => existsSync(join(root, file))).map(read);
    said = verdict(result, statement(body ?? "", documents.join("\n")));
    if (changedFiles(from).some((file) => SIMULATOR.some((path) => file.startsWith(path))))
      said.text = `The simulator differs from the base. Both sides used the one of this change.\n${said.text}`;
  }
  mkdirSync(join(root, ".logs"), { recursive: true });
  writeFileSync(
    join(root, ".logs", "behaviour.md"),
    `## Behaviour, compared by simulation\n\n\`\`\`text\n${said.text.replaceAll("```", "'''")}\n\`\`\`\n`,
  );
  console.log(said.text);
  console.log(`::notice title=Behaviour::${said.headline.replaceAll("\n", " ")}`);
  if (said.failed) process.exitCode = 1;
}

if (isMain(import.meta.url)) main(process.argv.slice(2));
