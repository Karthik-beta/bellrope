// The demo runs to its end, and notices a story that ended in another way.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { after, test } from "node:test";
import { answered, differences } from "./demo.ts";
import { clean } from "./runtime.ts";

after(clean);

test("the demo tells three stories that end as told", () => {
  const file = fileURLToPath(new URL("demo.ts", import.meta.url));
  const { status, stdout, stderr } = spawnSync(process.execPath, [file], { encoding: "utf8" });
  assert.equal(status, 0, stdout + stderr);
  assert.match(stdout, /website-down +acknowledged\n +backup-failed +resolved\n +disk-full +unanswered\n/);
  assert.match(stdout, /All three stories ended as told/);
});

test("the demo reports a story that ended in another way", () => {
  const history = ["opened", "taken", "acknowledged"].map((what) => ({ what, step: 0, at_ms: 0 }));
  const message = { message_id: 1, chat_id: 101, text: `${answered.text}\n\nAlert website-down: acknowledged by alex` };
  const state = { status: "acknowledged", history };
  assert.deepEqual(differences(answered, state, [message]), []);
  assert.match(differences(answered, { ...state, status: "open" }, [message]).join(), /status: expected/);
  assert.match(differences(answered, { ...state, history: history.slice(1) }, [message]).join(), /history: expected/);
  assert.match(differences(answered, state, [message, { ...message, chat_id: 102 }]).join(), /phones: expected/);
});
