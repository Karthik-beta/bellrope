// Runs the fast check when an agent wants to stop, and sends it back once if the check fails (AGT-5).
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { git, isMain, root } from "./lib.mjs";

if (isMain(import.meta.url)) {
  const { stop_hook_active: again } = /** @type {{ stop_hook_active?: boolean }} */ (
    JSON.parse(readFileSync(0, "utf8"))
  );
  // Sent back once is enough. After that the agent has to report the failure (AGT-16).
  if (!again && git("status", "--porcelain")) {
    const run = spawnSync(process.execPath, ["tools/check.mjs", "fast"], { cwd: root, encoding: "utf8" });
    if (run.status !== 0) {
      console.error(`${run.stdout}${run.stderr}\nCorrect this, or report plainly that it fails.`);
      process.exitCode = 2;
    }
  }
}
