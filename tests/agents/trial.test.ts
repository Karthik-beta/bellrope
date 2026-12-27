// The guide's commands work as written, and the trial notices a guide that is wrong (AGT-9, DOC-9).
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { after, before, test } from "node:test";
import { read } from "../../tools/lib.mjs";
import { clean, start } from "../skeleton/runtime.ts";
import { misleading, trial } from "./trial.ts";

const follow = [process.execPath, fileURLToPath(new URL("follow.mjs", import.meta.url))];

before(() => start());
after(clean);

test("the guide's commands send an alert and confirm it", async () => {
  const { saved, requests, wrongTurns } = await trial(follow, "guide-1");
  assert.deepEqual({ saved, requests, wrongTurns }, { saved: true, requests: 2, wrongTurns: 0 });
});

test("a guide with a mistake is reported as a failure", async () => {
  const { saved, wrongTurns } = await trial(follow, "guide-2", misleading(read("docs/guides/skeleton.md")));
  assert.equal(saved, false);
  assert.ok(wrongTurns > 0);
});
