// The guide's commands work as written, and the trial notices a guide that is wrong (AGT-9, DOC-9).
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { after, before, test } from "node:test";
import { read } from "../../tools/lib.mjs";
import { misleading, open, trial } from "./trial.ts";

const follow = [process.execPath, fileURLToPath(new URL("follow.mjs", import.meta.url))];

let stop: (() => Promise<void>) | undefined;
before(async () => {
  stop = await open();
});
after(() => stop?.());

test("the guide's commands send an alert, confirm it and resolve it", async () => {
  const { saved, requests, wrongTurns } = await trial(follow, "guide-1");
  assert.deepEqual({ saved, requests, wrongTurns }, { saved: true, requests: 3, wrongTurns: 0 });
});

test("a guide with a mistake is reported as a failure", async () => {
  const { saved, wrongTurns } = await trial(follow, "guide-2", misleading(read("docs/guides/alerts.md")));
  assert.equal(saved, false);
  assert.ok(wrongTurns > 0);
});
