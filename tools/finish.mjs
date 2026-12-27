// Looks at an agent's work when it wants to stop, and sends it back once if something is wrong (AGT-3, AGT-5).
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { closed } from "./guard.mjs";
import { base, changedFiles, git, isMain, lines, root } from "./lib.mjs";

/**
 * What to say about protected files that changed in any way, such as through a script.
 * @param {string[]} changed the files with changes that aren't committed
 * @param {boolean} unlocked
 * @param {string[]} [committed] the files that the branch's commits changed
 */
export function finding(changed, unlocked, committed = []) {
  if (unlocked) return undefined;
  const [open, kept] = [closed(changed), closed(committed)];
  const found = [
    open &&
      `${open}\nIt has changes that aren't committed. Undo the ones you made, and tell the maintainer. Leave any that you didn't make.`,
    kept &&
      `${kept}\nIt has changes committed on this branch. If you made them, tell the maintainer, and undo them in a new commit unless they were allowed. Leave any that you didn't make.`,
  ].filter(Boolean);
  return found.length > 0 ? found.join("\n") : undefined;
}

/** What the branch committed since it left main. Nothing, if this copy doesn't know where main is. */
function committedFiles() {
  try {
    return lines(git("diff", "--name-only", "--no-renames", base(), "HEAD"));
  } catch {
    return [];
  }
}

if (isMain(import.meta.url)) {
  const { stop_hook_active: again } = /** @type {{ stop_hook_active?: boolean }} */ (
    JSON.parse(readFileSync(0, "utf8"))
  );
  const changed = changedFiles("HEAD");
  // Sent back once is enough. After that the agent has to report the failure (AGT-16).
  if (!again) {
    const why = finding(changed, process.env.BELLROPE_UNLOCK === "1", committedFiles());
    const run =
      why || changed.length === 0
        ? undefined
        : spawnSync(process.execPath, ["tools/check.mjs", "fast"], { cwd: root, encoding: "utf8" });
    if (why) console.error(why);
    else if (run && run.status !== 0)
      console.error(`${run.stdout}${run.stderr}\nCorrect this, or report plainly that it fails.`);
    if (why || (run && run.status !== 0)) process.exitCode = 2;
  }
}
