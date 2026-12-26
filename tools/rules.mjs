// Project rules that no standard tool covers: exact versions, lockfiles and the layout list.
import { pathToFileURL } from "node:url";
import { changedFiles, git, lines, read, report } from "./lib.mjs";

const EXACT = /^=?\d+\.\d+\.\d+([.-][0-9A-Za-z.-]+)?$/;

/** Versions in a mise.toml or Cargo.toml that are not exact (TOOL-1). */
export function looseVersions(file, text) {
  const found = [];
  let section = "";
  for (const line of text.split("\n")) {
    section = line.match(/^\[+([^\]]+)\]/)?.[1] ?? section;
    if (!/(^|\.)(tools|(dev-|build-)?dependencies)(\.|$)/.test(section)) continue;
    const entry = line.match(/^("[^"]+"|[\w-]+)\s*=\s*(.+)$/);
    if (!entry || /\b(path|workspace)\s*=/.test(entry[2])) continue;
    const version = entry[2].match(/version\s*=\s*"([^"]*)"/)?.[1] ?? entry[2].match(/^"([^"]*)"/)?.[1];
    const exact = version && EXACT.test(version) && (!file.endsWith("Cargo.toml") || version.startsWith("="));
    if (!exact) found.push(`${file}: ${entry[1]} needs an exact version, not ${version ?? entry[2]}`);
  }
  return found;
}

/** Container images that are not pinned to a digest (TOOL-1). */
export const looseImages = (file, text) =>
  [...text.matchAll(/^FROM\s+(\S+)/gm)].filter(([, image]) => !/@sha256:[0-9a-f]{64}$/.test(image)).map(([, image]) => `${file}: ${image} needs an exact sha256 digest`);

const LOCKS = [
  ["Cargo.lock", /(^|\/)Cargo\.toml$/],
  ["mise.lock", /^mise\.toml$/],
  ["pnpm-lock.yaml", /(^|\/)(package\.json|pnpm-workspace\.yaml)$/],
];

/** Lockfiles that changed although no matching manifest did (CI-3). */
export const strayLocks = (changed) =>
  LOCKS.filter(([lock, manifest]) => changed.includes(lock) && !changed.some((file) => manifest.test(file))).map(([lock]) => `${lock} changed, but its manifest did not. Undo it, or change the manifest too`);

/** Folders that ARCHITECTURE.md does not explain (REP-1). */
export function unexplained(files, text) {
  const folders = new Set(files.filter((file) => file.includes("/")).map((file) => {
    const parts = file.split("/").slice(0, -1);
    return `${(["crates", "tests", "docs"].includes(parts[0]) ? parts.slice(0, 2) : parts.slice(0, 1)).join("/")}/`;
  }));
  return [...folders].filter((folder) => !text.includes(`| \`${folder}\` |`)).map((folder) => `ARCHITECTURE.md: add a one-line purpose for ${folder}`);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const files = lines(git("ls-files"));
  report([
    ...files.filter((file) => /(^|\/)(mise|Cargo)\.toml$/.test(file)).flatMap((file) => looseVersions(file, read(file))),
    ...files.filter((file) => /(^|\/)Dockerfile$/.test(file)).flatMap((file) => looseImages(file, read(file))),
    ...strayLocks(changedFiles()),
    ...unexplained(files, read("ARCHITECTURE.md")),
  ]);
}
