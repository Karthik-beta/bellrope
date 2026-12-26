// Keeps the core free of the outside world, and Cloudflare inside its adapter (RS-2, ARC-1, ARC-3, ARC-4).
import { spawnSync } from "node:child_process";
import { git, isMain, lines, read, report, root } from "./lib.mjs";

/** Everything the core may depend on. A new entry needs approval, like any dependency (ARC-4). */
const CORE_MAY_USE = new Set(["vstd"]);
/** Crates that reach Cloudflare or its JavaScript runtime. */
const CLOUDFLARE = /^(worker(-.+)?|wasm-bindgen(-.+)?|js-sys|web-sys)$/;

/** @type {[RegExp, string][]} */
const OUTSIDE = [
  [
    /\bstd\s*::|\bextern\s+crate\s+(?!alloc\b)\w+/,
    "uses the standard library, which can reach the clock, network, files and environment",
  ],
  [/\b(option_)?env!|\binclude(_str|_bytes)?!/, "reads the environment or a file while building"],
  [/\b(worker|js_sys|web_sys|wasm_bindgen)\s*::/, "uses Cloudflare"],
];

/**
 * @typedef {{ name: string, manifest_path: string, dependencies: { name: string, kind: string | null }[] }} Package
 * @param {Package[]} packages
 */
export function dependencyProblems(packages) {
  return packages.flatMap(({ name, dependencies }) => {
    const found = [];
    for (const { name: used, kind } of dependencies) {
      if (name !== "bellrope-cloudflare" && CLOUDFLARE.test(used))
        found.push(`${name}: only bellrope-cloudflare may use ${used} (ARC-3)`);
      else if (name === "bellrope-core" && kind !== "dev" && !CORE_MAY_USE.has(used))
        found.push(`${name}: ${used} is not on the core's list in tools/architecture.mjs (ARC-4)`);
    }
    return found;
  });
}

/**
 * Lines in the core that reach outside it. Comments don't count.
 * @param {string} file
 * @param {string} text
 */
export const outsideUses = (file, text) =>
  text
    .split("\n")
    .flatMap((line, index) =>
      OUTSIDE.filter(([pattern]) => pattern.test(line.replace(/\/\/.*/, ""))).map(
        ([, why]) => `${file}:${index + 1}: ${why} (ARC-1)`,
      ),
    );

/**
 * @param {string} file
 * @param {string} text
 */
export const missingLints = (file, text) =>
  /^\[lints\]\s*\nworkspace = true$/m.test(text)
    ? []
    : [`${file}: add [lints] with workspace = true, which forbids unsafe code (RS-2)`];

if (isMain(import.meta.url)) {
  const result = spawnSync("cargo", ["metadata", "--locked", "--no-deps", "--format-version", "1"], {
    cwd: root,
    encoding: "utf8",
  });
  if (result.status !== 0) throw new Error(result.stderr);
  const { packages } = /** @type {{ packages: Package[] }} */ (JSON.parse(result.stdout));
  report([
    ...dependencyProblems(packages),
    ...lines(git("ls-files", "crates/core/src"))
      .filter((file) => file.endsWith(".rs"))
      .flatMap((file) => outsideUses(file, read(file))),
    ...lines(git("ls-files", "crates/*/Cargo.toml")).flatMap((file) => missingLints(file, read(file))),
  ]);
}
