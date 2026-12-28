// Checks the Quint models: types, their tests, random histories, and every reachable state (PRF-6, SIM-2).
// BELLROPE_MODEL=engine or BELLROPE_MODEL=overlap checks only that one.
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import { delimiter, dirname, join } from "node:path";
import { isMain, read, report, root } from "./lib.mjs";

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

/** What is checked in each model. TLC visits every state of the small size, without a limit on steps.
 * @type {Record<string, string[][]>} */
const MODELS = {
  engine: [
    ["typecheck"],
    ["test", "--main=examples"],
    ["run", "--main=large", INVARIANT, "--max-samples=20000", "--max-steps=25"],
    ["verify", "--main=small", INVARIANT, "--backend=tlc"],
  ],
  overlap: [
    ["typecheck"],
    ["run", "--main=large", INVARIANT, "--max-samples=20000", "--max-steps=40"],
    ["verify", "--main=small", INVARIANT, "--backend=tlc"],
    ["verify", "--main=restarts", INVARIANT, "--backend=tlc"],
  ],
};

/** The modules that lack a repair, and the property that each must break.
 * @param {string} spec */
const lacking = (spec) =>
  [...spec.matchAll(/^\/\/\/ .*: breaks (\w+)\.\nmodule (\w+) \{$/gm)].map(([, property = "", main = ""]) => ({
    main,
    property,
  }));

/**
 * Names the broken property and the shortest way there. The first check only says that something in `safe` is broken.
 * @param {string} quint
 * @param {NodeJS.ProcessEnv & { QUINT_HOME: string }} env
 * @param {string} spec
 * @param {string} main the module that was checked
 */
function explain(quint, env, spec, main) {
  const known = properties(read(spec));
  const file = join(env.QUINT_HOME, "trace_0.itf.json");
  rmSync(file, { force: true });
  // Quint keeps the best traces it finds, and puts the shortest violation first.
  const search = ["--n-traces=50", "--max-samples=20000", "--max-steps=25", "--mbt"];
  // Fixed, because the broken example of PRF-6 needs this search to find its violation every time, on any machine.
  const fixed = ["--seed=1", "--n-threads=1"];
  const out = `--out-itf=${join(env.QUINT_HOME, "trace_{seq}.itf.json")}`;
  const step = ["run", spec, `--main=${main}`, ...search, ...fixed, out, "--invariants", ...known.keys()];
  const { stdout } = spawnSync(process.execPath, [quint, ...step], { cwd: root, env, encoding: "utf8" });
  const broken = [...known].filter(([name]) => new RegExp(`❌ ${name}$`, "m").test(stdout));
  if (broken.length === 0 || !existsSync(file))
    return ["No property is named, because a second search found no violation"];
  const { states } = /** @type {{ states: Record<string, unknown>[] }} */ (JSON.parse(readFileSync(file, "utf8")));
  return [
    ...broken.map(([name, line]) => `Broken property: ${name} (${spec}:${line})`),
    `Shortest trace found: ${states.map((state) => state["mbt::actionTaken"]).join(", ")}`,
  ];
}

if (isMain(import.meta.url)) {
  const env = { ...process.env, ...quintEnvironment() };
  const quint = join(root, "node_modules", "@informalsystems", "quint", "dist", "src", "cli.js");
  /** @param {string[]} step */
  const start = (...step) => {
    const began = Date.now();
    const run = spawnSync(process.execPath, [quint, ...step], { cwd: root, env, encoding: "utf8" });
    console.log(`${run.stdout}\nquint ${step.join(" ")}: ${((Date.now() - began) / 1000).toFixed(1)} s`);
    return run;
  };
  /**
   * The problems of one model. It stops at the first step that fails.
   * @param {string} name
   * @param {string[][]} steps
   */
  const check = (name, steps) => {
    const spec = `spec/${name}.qnt`;
    for (const [command = "", ...args] of steps) {
      const { status, stderr } = start(command, spec, ...args);
      if (status === 0) continue;
      const main = args.find((arg) => arg.startsWith("--main="))?.slice("--main=".length) ?? "";
      const why = args.includes(INVARIANT) ? explain(quint, env, spec, main) : [];
      return [`quint ${command} ${spec} ${args.join(" ")}`, stderr, ...why];
    }
    return lacking(read(spec)).flatMap(({ main, property }) => {
      // Fixed, so that the result is the same each time and on any machine.
      const fixed = ["--seed=1", "--n-threads=1", "--max-samples=100000", "--max-steps=40", "--verbosity=2"];
      const { stdout } = start("run", spec, `--main=${main}`, `--invariant=${property}`, ...fixed);
      return stdout.includes(`❌ ${property}`) ? [] : [`${spec}: ${main} no longer breaks ${property} (SIM-2)`];
    });
  };
  const only = process.env["BELLROPE_MODEL"];
  const chosen = Object.entries(MODELS).filter(([name]) => !only || name === only);
  if (chosen.length === 0) throw new Error(`There is no model ${only}`);
  report(chosen.flatMap(([name, steps]) => check(name, steps)));
}
