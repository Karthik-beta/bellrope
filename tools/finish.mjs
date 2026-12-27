// Looks at an agent's work when it wants to stop, and sends it back once if something is wrong (AGT-3, AGT-5).
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { closed } from "./guard.mjs";
import { changedFiles, isMain, root } from "./lib.mjs";

/**
 * What to say about protected files that changed in any way, such as through a script.
 * @param {string[]} changed
 * @param {boolean} unlocked
 */
export function finding(changed, unlocked) {
  const why = unlocked ? undefined : closed(changed);
  return (
    why &&
    `${why}\nIt has changes that aren't committed. Undo the ones you made, and tell the maintainer. Leave any that you didn't make.`
  );
}

if (isMain(import.meta.url)) {
  const { stop_hook_active: again } = /** @type {{ stop_hook_active?: boolean }} */ (
    JSON.parse(readFileSync(0, "utf8"))
  );
  const changed = changedFiles("HEAD");
  // Sent back once is enough. After that the agent has to report the failure (AGT-16).
  if (!again && changed.length > 0) {
    const why = finding(changed, process.env.BELLROPE_UNLOCK === "1");
    const run = why
      ? undefined
      : spawnSync(process.execPath, ["tools/check.mjs", "fast"], { cwd: root, encoding: "utf8" });
    if (why) console.error(why);
    else if (run?.status !== 0)
      console.error(`${run?.stdout}${run?.stderr}\nCorrect this, or report plainly that it fails.`);
    if (why || run?.status !== 0) process.exitCode = 2;
  }
}
