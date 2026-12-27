// Builds the files a release would hold, in target/release-files. It publishes nothing (CI-7).
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { git, isMain, root } from "./lib.mjs";

/** @param {string} command @param {string[]} args */
const run = (command, ...args) => {
  const { status } = spawnSync(command, args, { cwd: root, stdio: "inherit" });
  if (status !== 0) throw new Error(`${command} ${args.join(" ")} failed`);
};

/**
 * A bill of materials in SPDX 2.3, from the lines of `cargo tree`: every crate inside the Worker, its own first.
 * @param {string[]} tree `name vVERSION|LICENCE` lines @param {string} commit @param {string} created
 */
export function billOfMaterials(tree, commit, created) {
  const packages = [...new Set(tree.map((line) => line.replace(" (*)", "")))].map((line) => {
    const [, name = "", version = "", licence = ""] = /^(\S+) v(\S+)[^|]*\|(.*)$/.exec(line) ?? [];
    if (!name) throw new Error(`cargo tree printed an unknown line: ${line}`);
    const own = name.startsWith("bellrope-");
    return {
      SPDXID: `SPDXRef-${name.replaceAll("_", "-")}-${version.replace("+", "-")}`,
      name,
      versionInfo: version,
      downloadLocation: own ? "NOASSERTION" : `https://crates.io/api/v1/crates/${name}/${version}/download`,
      filesAnalyzed: false,
      licenseConcluded: "NOASSERTION",
      licenseDeclared: licence.replaceAll("/", " OR ") || "NOASSERTION",
      copyrightText: "NOASSERTION",
    };
  });
  const [worker, ...inside] = packages;
  if (!worker) throw new Error("cargo tree printed nothing");
  return {
    spdxVersion: "SPDX-2.3",
    dataLicense: "CC0-1.0",
    SPDXID: "SPDXRef-DOCUMENT",
    name: "bellrope",
    documentNamespace: `https://github.com/Karthik-beta/bellrope/sbom/${commit}`,
    creationInfo: { created, creators: ["Tool: bellrope-release"] },
    packages,
    relationships: [
      { spdxElementId: "SPDXRef-DOCUMENT", relationshipType: "DESCRIBES", relatedSpdxElement: worker.SPDXID },
      ...inside.map(({ SPDXID }) => ({
        spdxElementId: worker.SPDXID,
        relationshipType: "CONTAINS",
        relatedSpdxElement: SPDXID,
      })),
    ],
  };
}

if (isMain(import.meta.url)) {
  const out = join(root, "target", "release-files");
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  run("cargo", "package", "--locked", "-p", "bellrope-core", "--target-dir", "target/package");
  run("node", "tools/worker.mjs", "build");
  const packages = join(root, "target", "package", "package");
  for (const file of readdirSync(packages).filter((name) => name.endsWith(".crate")))
    cpSync(join(packages, file), join(out, file));
  run(
    "tar",
    "-czf",
    "target/release-files/bellrope-skeleton.tar.gz",
    "-C",
    "crates/cloudflare",
    "build",
    "wrangler.json",
  );
  const tree = execFileSync(
    "cargo",
    ["tree", "--locked", "-p", "bellrope-cloudflare", "--target", "wasm32-unknown-unknown"].concat([
      "-e",
      "normal",
      "--prefix",
      "none",
      "-f",
      "{p}|{l}",
    ]),
    { cwd: root, encoding: "utf8" },
  );
  const materials = billOfMaterials(
    tree.trim().split(/\r?\n/),
    git("rev-parse", "HEAD").trim(),
    `${new Date().toISOString().slice(0, 19)}Z`,
  );
  writeFileSync(join(out, "bellrope.spdx.json"), `${JSON.stringify(materials, null, 2)}\n`);
  const sums = readdirSync(out).map(
    (file) =>
      `${createHash("sha256")
        .update(readFileSync(join(out, file)))
        .digest("hex")}  ${file}`,
  );
  writeFileSync(join(out, "SHA256SUMS"), `${sums.join("\n")}\n`);
  console.log(sums.join("\n"));
}
