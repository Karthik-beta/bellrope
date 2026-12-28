// Checks the Quint model: types, their tests, random histories, and every reachable state (PRF-6).
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { delimiter, dirname, join } from "node:path";
import { isMain, read, report, root } from "./lib.mjs";

const SPEC = "spec/engine.qnt";
const INVARIANT = "--invariant=safe";
const windows = process.platform === "win32";

/** @param {string} name */
export const locate = (name) => {
  const folder = (process.env.PATH ?? "").split(delimiter).find((entry) => existsSync(join(entry, name)));
  if (!folder) throw new Error(`${name} is not installed. Run: mise run setup`);
  return join(folder, name);
};

/**
 * Quint downloads its helpers without checking them, unless it finds them in its own folder.
 * This puts the copies there that mise installed and checked.
 */
export function quintEnvironment() {
  const home = join(root, "target", "quint");
  const evaluator = windows ? "quint_evaluator.exe" : "quint_evaluator";
  const apalache = windows ? "apalache-mc.bat" : "apalache-mc";
  if (!existsSync(join(home, "rust-evaluator-v0.8.0", evaluator))) {
    mkdirSync(join(home, "rust-evaluator-v0.8.0"), { recursive: true });
    cpSync(locate(evaluator), join(home, "rust-evaluator-v0.8.0", evaluator));
  }
  if (!existsSync(join(home, "apalache-dist-0.62.4", "apalache", "bin", apalache))) {
    cpSync(dirname(dirname(locate(apalache))), join(home, "apalache-dist-0.62.4", "apalache"), { recursive: true });
  }
  return { QUINT_HOME: home, PATH: `${join(root, "node_modules", ".bin")}${delimiter}${process.env.PATH ?? ""}` };
}

/**
 * The properties that make up `safe`, each with its line in the model.
 * @param {string} spec
 * @returns {Map<string, number>}
 */
export function properties(spec) {
  const names = [...(spec.match(/^ *val safe = all \{([^}]*)\}/m)?.[1] ?? "").matchAll(/\w+/g)].map(([name]) => name);
  const all = spec.split("\n");
  return new Map(names.map((name) => [name, all.findIndex((line) => line.trim().startsWith(`val ${name} =`)) + 1]));
}

/**
 * Names the broken property and the shortest way there. The first check only says that something in `safe` is broken.
 * @param {string} quint
 * @param {NodeJS.ProcessEnv & { QUINT_HOME: string }} env
 * @param {string} main the module that was checked
 */
function explain(quint, env, main) {
  const known = properties(read(SPEC));
  const file = join(env.QUINT_HOME, "trace_0.itf.json");
  rmSync(file, { force: true });
  // Quint keeps the best traces it finds, and puts the shortest violation first.
  const search = ["--n-traces=50", "--max-samples=20000", "--max-steps=25", "--mbt"];
  // Fixed, because the broken example of PRF-6 needs this search to find its violation every time, on any machine.
  const fixed = ["--seed=1", "--n-threads=1"];
  const out = `--out-itf=${join(env.QUINT_HOME, "trace_{seq}.itf.json")}`;
  const step = ["run", SPEC, `--main=${main}`, ...search, ...fixed, out, "--invariants", ...known.keys()];
  const { stdout } = spawnSync(process.execPath, [quint, ...step], { cwd: root, env, encoding: "utf8" });
  const broken = [...known].filter(([name]) => new RegExp(`❌ ${name}$`, "m").test(stdout));
  if (broken.length === 0 || !existsSync(file))
    return ["No property is named, because a second search found no violation"];
  const { states } = /** @type {{ states: Record<string, unknown>[] }} */ (JSON.parse(readFileSync(file, "utf8")));
  return [
    ...broken.map(([name, line]) => `Broken property: ${name} (${SPEC}:${line})`),
    `Shortest trace found: ${states.map((state) => state["mbt::actionTaken"]).join(", ")}`,
  ];
}

if (isMain(import.meta.url)) {
  const env = { ...process.env, ...quintEnvironment() };
  const steps = [
    ["typecheck", SPEC],
    ["test", SPEC, "--main=examples"],
    ["run", SPEC, "--main=large", INVARIANT, "--max-samples=20000", "--max-steps=25"],
    // TLC visits every state of the small size, without a limit on steps.
    ["verify", SPEC, "--main=small", INVARIANT, "--backend=tlc"],
  ];
  const quint = join(root, "node_modules", "@informalsystems", "quint", "dist", "src", "cli.js");
  for (const step of steps) {
    const run = spawnSync(process.execPath, [quint, ...step], { cwd: root, env, encoding: "utf8" });
    console.log(run.stdout);
    if (run.status !== 0) {
      const main = step.find((arg) => arg.startsWith("--main="))?.slice("--main=".length) ?? "";
      report([`quint ${step.join(" ")}`, run.stderr, ...(step.includes(INVARIANT) ? explain(quint, env, main) : [])]);
      break;
    }
  }
}
