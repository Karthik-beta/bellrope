// The part of `mise run setup` that follows the tool install.
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync } from "node:fs";

const run = (command, ...args) => execFileSync(command, args, { stdio: "inherit" });

// Rust needs a C linker, which mise does not provide.
if (process.platform === "linux" && spawnSync("cc", ["--version"]).error) {
  const sudo = process.getuid() === 0 ? [] : ["sudo"];
  run(...sudo, "apt-get", "update", "-qq");
  run(...sudo, "apt-get", "install", "-y", "-qq", "--no-install-recommends", "gcc", "libc6-dev");
}
if (existsSync(".git")) run("git", "config", "core.hooksPath", "tools/hooks");
console.log("Setup finished. Next: mise run check:fast");
