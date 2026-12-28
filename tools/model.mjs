// Checks the Quint model: types, their tests, random histories, and every reachable state (PRF-6).
import { spawnSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync } from "node:fs";
import { delimiter, dirname, join } from "node:path";
import { isMain, report, root } from "./lib.mjs";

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
      report([`quint ${step.join(" ")}`, run.stderr]);
      break;
    }
  }
}
