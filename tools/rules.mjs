// Project rules that no standard tool covers: exact versions, lockfiles and the layout list.
import { changedFiles, git, isMain, lines, read, report } from "./lib.mjs";

// Binaryen numbers its releases like 134.a, and Java adds the name of its builder.
const EXACT = /^=?([a-z]+-)?\d+\.(\d+\.\d+|[a-z])([.+-][0-9A-Za-z.+-]+)?$/;

/** Versions in a mise.toml or Cargo.toml that are not exact (TOOL-1).
 * @param {string} file
 * @param {string} text */
export function looseVersions(file, text) {
  /** @type {string[]} */
  const found = [];
  let section = "";
  for (const line of text.split("\n")) {
    section = line.match(/^\[+([^\]]+)\]/)?.[1] ?? section;
    if (!/(^|\.)(tools|(dev-|build-)?dependencies)(\.|$)/.test(section)) continue;
    const entry = line.match(/^("[^"]+"|[\w-]+)\s*=\s*(.+)$/);
    if (!entry || /\b(path|workspace)\s*=/.test(entry[2] ?? "")) continue;
    const value = entry[2] ?? "";
    const version = value.match(/version\s*=\s*"([^"]*)"/)?.[1] ?? value.match(/^"([^"]*)"/)?.[1];
    const exact = version && EXACT.test(version) && (!file.endsWith("Cargo.toml") || version.startsWith("="));
    if (!exact) found.push(`${file}: ${entry[1]} needs an exact version, not ${version ?? value}`);
  }
  return found;
}

/** Container images that are not pinned to a digest (TOOL-1). An earlier stage of the same file needs none.
 * @param {string} file
 * @param {string} text */
export const looseImages = (file, text) =>
  [...text.matchAll(/^FROM\s+(\S+)/gm)]
    .filter(
      ({ 1: image = "", index }) =>
        !/@sha256:[0-9a-f]{64}$/.test(image) &&
        ![...text.slice(0, index).matchAll(/^FROM\s+\S+\s+AS\s+(\S+)/gim)].some(([, stage]) => stage === image),
    )
    .map(([, image]) => `${file}: ${image} needs an exact sha256 digest`);

/** @type {[string, RegExp][]} */
const LOCKS = [
  ["Cargo.lock", /(^|\/)Cargo\.toml$/],
  ["mise.lock", /^mise\.toml$/],
  ["pnpm-lock.yaml", /(^|\/)(package\.json|pnpm-workspace\.yaml)$/],
];

/** Lockfiles that changed although no matching manifest did (CI-3).
 * @param {string[]} changed */
export const strayLocks = (changed) =>
  LOCKS.filter(([lock, manifest]) => changed.includes(lock) && !changed.some((file) => manifest.test(file))).map(
    ([lock]) => `${lock} changed, but its manifest did not. Undo it, or change the manifest too`,
  );

/** Packages without an exact version (TOOL-1).
 * @param {string} file
 * @param {string} text */
export function loosePackages(file, text) {
  const { dependencies, devDependencies } = /** @type {Record<string, Record<string, string>>} */ (JSON.parse(text));
  return Object.entries({ ...dependencies, ...devDependencies })
    .filter(([, version]) => !EXACT.test(version))
    .map(([name, version]) => `${file}: ${name} needs an exact version, not ${version}`);
}

/** Folders that ARCHITECTURE.md does not explain (REP-1).
 * @param {string[]} files
 * @param {string} text */
export function unexplained(files, text) {
  const folders = new Set(
    files
      .filter((file) => file.includes("/"))
      .map((file) => {
        const parts = file.split("/").slice(0, -1);
        return `${(["crates", "tests", "docs"].includes(parts[0] ?? "") ? parts.slice(0, 2) : parts.slice(0, 1)).join("/")}/`;
      }),
  );
  return [...folders]
    .filter((folder) => !text.includes(`| \`${folder}\` |`))
    .map((folder) => `ARCHITECTURE.md: add a one-line purpose for ${folder}`);
}

/** The ways the adapter names what it stores. A name that reaches storage another way isn't seen. */
const STORED = [
  /(?:storage\s*\.\s*(?:get|put|put_raw)(?:::<[^"]*?>)?|\bkeep)\(\s*"([a-z_]+:?)"/g,
  /\bstored(?:::<[^"]*?>)?\(&[\w.]+, "([a-z_]+)"/g,
  /\("([a-z_]+)"\.to_owned\(\), /g,
  /format!\("([a-z_]+:)(?!\/)/g,
];

/** Stored names that no comment of the fixed examples mentions between backticks (ENG-11).
 * @param {string[]} sources
 * @param {string} examples */
export function withoutExample(sources, examples) {
  const names = new Set(
    sources.flatMap((text) => STORED.flatMap((way) => [...text.matchAll(way)].map(([, name = ""]) => name))),
  );
  const comments = examples.split("\n").filter((line) => line.startsWith("///"));
  return [...names]
    .filter((name) => !comments.some((line) => line.includes(`\`${name}\``)))
    .map((name) => `crates/cloudflare/tests/saved.rs: stored name ${name} has no example`);
}

if (isMain(import.meta.url)) {
  const files = lines(git("ls-files"));
  report([
    ...files
      .filter((file) => /(^|\/)(mise|Cargo)\.toml$/.test(file))
      .flatMap((file) => looseVersions(file, read(file))),
    ...files.filter((file) => /(^|\/)package\.json$/.test(file)).flatMap((file) => loosePackages(file, read(file))),
    ...files.filter((file) => /(^|\/)Dockerfile$/.test(file)).flatMap((file) => looseImages(file, read(file))),
    ...strayLocks(changedFiles()),
    ...unexplained(files, read("ARCHITECTURE.md")),
    ...withoutExample(
      files.filter((file) => /^crates\/cloudflare\/src\/[^/]+\.rs$/.test(file)).map((file) => read(file)),
      read("crates/cloudflare/tests/saved.rs"),
    ),
  ]);
}
