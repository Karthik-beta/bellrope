// Keeps the core free of the outside world, and Cloudflare inside its adapter (RS-2, ARC-1, ARC-3, ARC-4).
// Also keeps every waiting point of an alert's object marked (SIM-2).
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

/** Where an alert's object waits. */
const WAITING = ["pager", "alert", "engine_object"].map((name) => `crates/cloudflare/src/${name}.rs`);
/** The calls to storage during which Cloudflare runs no other event. `sync` isn't one of them. */
const ALONE =
  /^(storage\.|\)\??\.|self\.|Self::)(get|get_multiple|put|put_multiple_raw|delete|delete_all|list|list_with_options|get_alarm|set_alarm)$|^stored(_text)?$/;

/**
 * What each `.await` waits for, such as `host.save`, with its line.
 * @param {string} text
 */
function waits(text) {
  // Comments become spaces, so that every position stays the same.
  const code = text.replace(/\/\/.*/g, (comment) => " ".repeat(comment.length));
  return [...code.matchAll(/\.await\b/g)].map(({ index }) => {
    let at = code.slice(0, index).trimEnd().length;
    for (let open = 0; at > 0;) {
      at -= 1;
      open += { ")": 1, "(": -1 }[code[at] ?? ""] ?? 0;
      if (open === 0) break;
    }
    const call = code.slice(0, at).replace(/::<[^;{}]*>$/, "");
    const [, owner = "", name = ""] = call.match(/((?:\w+|\)\??)\s*\.\s*|\w+::)?(\w+)$/) ?? [];
    return { line: code.slice(0, index).split("\n").length, call: owner.replace(/\s/g, "") + name };
  });
}

/**
 * Waiting points without the right mark. `// storage` means that nothing else can run meanwhile, and `// others` that
 * other events of the same alert can, so `spec/overlap.qnt` must cover it. A function that waits for others anywhere
 * is itself such a wait. What isn't known counts as others.
 * @param {Map<string, string>} files
 */
export function unmarkedWaits(files) {
  const found = [...files].flatMap(([file, text]) => {
    const all = text.split("\n");
    /** @param {number} line */
    const inside = (line) => all.slice(0, line).findLast((above) => /^\s*(pub )?async fn \w+/.test(above));
    return waits(text).map(({ line, call }) => ({
      place: `${file}:${line}`,
      call,
      // At the end of the line, or alone above it, because the formatter moves a comment that follows a brace.
      mark: (all[line - 1]?.match(/\/\/ (storage|others)$/) ?? all[line - 2]?.match(/^\s*\/\/ (storage|others)$/))?.[1],
      within: inside(line)?.match(/fn (\w+)/)?.[1] ?? "",
    }));
  });
  const own = new Set(
    [...files.values()].flatMap((text) => [...text.matchAll(/async fn (\w+)/g)].map(([, name]) => name)),
  );
  /** @type {Set<string>} */
  const others = new Set();
  /** @param {string} call */
  const kind = (call) => {
    const mine = call.match(/^(?:(?:self|host|alert)\.)?(\w+)$/)?.[1];
    if (mine && own.has(mine)) return others.has(mine) ? "others" : "storage";
    return ALONE.test(call) ? "storage" : "others";
  };
  for (let before = -1; before < others.size;) {
    before = others.size;
    for (const { call, within } of found) if (kind(call) === "others") others.add(within);
  }
  return found
    .filter(({ call, mark }) => mark !== kind(call))
    .map(({ place, call }) => `${place}: mark what waits for ${call} with // ${kind(call)} (SIM-2)`);
}

if (isMain(import.meta.url)) {
  const result = spawnSync("cargo", ["metadata", "--locked", "--no-deps", "--format-version", "1"], {
    cwd: root,
    encoding: "utf8",
  });
  if (result.status !== 0) throw new Error(result.stderr);
  const { packages } = /** @type {{ packages: Package[] }} */ (JSON.parse(result.stdout));
  report([
    ...unmarkedWaits(new Map(WAITING.map((file) => [file, read(file)]))),
    ...dependencyProblems(packages),
    ...lines(git("ls-files", "crates/core/src"))
      .filter((file) => file.endsWith(".rs"))
      .flatMap((file) => outsideUses(file, read(file))),
    ...lines(git("ls-files", "crates/*/Cargo.toml")).flatMap((file) => missingLints(file, read(file))),
  ]);
}
