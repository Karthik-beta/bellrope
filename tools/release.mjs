// Builds the files a release would hold, in target/release-files. It publishes nothing (CI-7).
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { isMain, root } from "./lib.mjs";

/** @param {string} command @param {string[]} args */
const run = (command, ...args) => {
  const { status } = spawnSync(command, args, { cwd: root, stdio: "inherit" });
  if (status !== 0) throw new Error(`${command} ${args.join(" ")} failed`);
};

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
  const sums = readdirSync(out).map(
    (file) =>
      `${createHash("sha256")
        .update(readFileSync(join(out, file)))
        .digest("hex")}  ${file}`,
  );
  writeFileSync(join(out, "SHA256SUMS"), `${sums.join("\n")}\n`);
  console.log(sums.join("\n"));
}
