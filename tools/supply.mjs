// Checks what the project depends on: licences, known vulnerabilities, and how new a release is (CI-4, CI-5).
import { spawnSync } from "node:child_process";
import { base, git, isMain, read, report, root } from "./lib.mjs";

/** Licences of development tools. None of these packages is part of what Bellrope ships. */
const LICENCES = new Set([
  "0BSD",
  "Apache-2.0",
  "Apache 2.0",
  "BlueOak-1.0.0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "CC0-1.0",
  "ISC",
  "MIT",
  "MIT OR Apache-2.0",
]);
/** sharp comes with Wrangler and links to libvips, which keeps its own licence. Nothing here is distributed. */
const EXCEPTIONS = /^@img\/sharp-/;

/**
 * @param {Record<string, { name: string }[]>} licences package lists by licence, as pnpm prints them
 */
export const bannedLicences = (licences) =>
  Object.entries(licences).flatMap(([licence, packages]) =>
    LICENCES.has(licence)
      ? []
      : packages
          .filter(({ name }) => !EXCEPTIONS.test(name))
          .map(({ name }) => `${name}: the licence ${licence} isn't allowed (CI-5)`),
  );

/** @typedef {{ kind: "npm" | "cargo", name: string, version: string }} Release */

/**
 * The outside packages in a lockfile.
 * @param {string} cargo
 * @param {string} npm
 * @returns {Release[]}
 */
export function releases(cargo, npm) {
  const crates = [...cargo.matchAll(/^name = "([^"]+)"\nversion = "([^"]+)"\nsource = "registry/gm)];
  const packages = [
    ...((npm.split(/^packages:$/m)[1] ?? "")
      .split(/^snapshots:$/m)[0]
      ?.matchAll(/^ {2}'?((?:@[^/]+\/)?[^@'\s]+)@([^:'(]+)'?:$/gm) ?? []),
  ];
  return [
    ...crates.map(([, name = "", version = ""]) => ({ kind: /** @type {const} */ ("cargo"), name, version })),
    ...packages.map(([, name = "", version = ""]) => ({ kind: /** @type {const} */ ("npm"), name, version })),
  ];
}

/**
 * Releases that are newer than the wait allows.
 * @param {(Release & { published: string })[]} added
 * @param {number} days
 * @param {number} now
 */
export const tooNew = (added, days, now) =>
  added
    .filter(({ published }) => now - Date.parse(published) < days * 86_400_000)
    .map(
      ({ name, version }) =>
        `${name} ${version} came out less than ${days} days ago. Wait, or use an older release (CI-4)`,
    );

/** @param {Release} release */
async function publishedOn({ kind, name, version }) {
  const url =
    kind === "npm"
      ? `https://registry.npmjs.org/${encodeURIComponent(name)}`
      : `https://crates.io/api/v1/crates/${encodeURIComponent(name)}/${encodeURIComponent(version)}`;
  const answer = await fetch(url, { headers: { "user-agent": "release-age-check" } });
  if (!answer.ok) throw new Error(`${url} answered ${answer.status}`);
  const body = /** @type {{ time?: Record<string, string>, version?: { created_at: string } }} */ (await answer.json());
  const date = kind === "npm" ? body.time?.[version] : body.version?.created_at;
  if (!date) throw new Error(`${url} gives no date for ${version}`);
  return date;
}

/** @param {string} file */
const before = (file) => {
  try {
    return git("show", `${base()}:${file}`);
  } catch {
    return ""; // the file is new
  }
};

/**
 * @param {string[]} args
 * @returns {unknown}
 */
function pnpm(...args) {
  const run = spawnSync("pnpm", args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 26 });
  if (!run.stdout?.trim().startsWith("{")) throw new Error(`pnpm ${args.join(" ")}\n${run.stdout}${run.stderr}`);
  return JSON.parse(run.stdout);
}

if (isMain(import.meta.url)) {
  const { releaseWaitDays: days } = /** @type {{ releaseWaitDays: number }} */ (JSON.parse(read("budgets.json")));
  const audit =
    /** @type {{ advisories: Record<string, { module_name: string, title: string, severity: string, patched_versions: string }> }} */ (
      pnpm("audit", "--json")
    );
  if (!audit.advisories) throw new Error(`pnpm audit gave no answer: ${JSON.stringify(audit)}`);
  const problems = [
    ...bannedLicences(/** @type {Record<string, { name: string }[]>} */ (pnpm("licenses", "list", "--json"))),
    ...Object.values(audit.advisories).map(
      ({ module_name: name, title, severity, patched_versions: fixed }) =>
        `${name}: ${title} (${severity}, fixed in ${fixed}) (CI-5)`,
    ),
  ];
  if (days > 0) {
    const known = new Set(
      releases(before("Cargo.lock"), before("pnpm-lock.yaml")).map((release) => Object.values(release).join(" ")),
    );
    const added = releases(read("Cargo.lock"), read("pnpm-lock.yaml")).filter(
      (release) => !known.has(Object.values(release).join(" ")),
    );
    const dated = [];
    // One at a time, because crates.io asks for no more than one request each second.
    for (const release of added) dated.push({ ...release, published: await publishedOn(release) });
    problems.push(...tooNew(dated, days, Date.now()));
  }
  report(problems);
}
