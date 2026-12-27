// One fake alert from end to end, in Cloudflare's own runtime on this machine (SKL-1 to SKL-4, SKL-6, SKL-8).
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { address, clean, kill, output, secret, start } from "./runtime.ts";

const counted = '{"count":1,"counted":true}';

async function call(method: string, id: string, authorization = `Bearer ${secret}`): Promise<[number, string]> {
  const reply = await fetch(`${address()}/alerts/${id}`, { method, headers: authorization ? { authorization } : {} });
  return [reply.status, await reply.text()];
}

async function untilCounted(id: string): Promise<void> {
  for (let tries = 0; tries < 60; tries += 1) {
    if ((await call("GET", id))[1] === counted) return;
    await sleep(500);
  }
  assert.fail(`${id} was not counted within 30 seconds\n${output().slice(-3000)}`);
}

const entries = (id: string): { step?: string; version?: string }[] =>
  output()
    .split("\n")
    .filter((line) => line.includes(`"alert_id":"${id}"`))
    .map((line) => JSON.parse(line.slice(line.indexOf("{"), line.lastIndexOf("}") + 1)) as { step?: string });

before(() => start());
after(clean);

test("a request without the right secret is refused and saves nothing", async () => {
  for (const wrong of ["", "Bearer wrong", `Bearer ${"0".repeat(secret.length)}`]) {
    assert.equal((await call("POST", "refused", wrong))[0], 401);
  }
  assert.equal((await call("GET", "refused"))[0], 404);
});

test("an alert survives a forced restart and is counted once, even when its timer repeats", async () => {
  for (const id of ["normal", "repeat-1"]) {
    assert.deepEqual(await call("POST", id), [200, '{"count":0,"counted":false}']);
  }
  await kill();
  await start();
  assert.equal((await call("GET", "normal"))[0], 200);
  await untilCounted("normal");
  await untilCounted("repeat-1");
  for (let tries = 0; tries < 40 && !entries("repeat-1").some(({ step }) => step === "repeated"); tries += 1) {
    await sleep(500);
  }
  assert.deepEqual(await call("GET", "repeat-1"), [200, counted]);
  assert.deepEqual(
    entries("normal").map(({ step }) => step),
    ["saved", "counted"],
  );
  assert.ok(
    entries("repeat-1").some(({ step }) => step === "repeated"),
    "the timer was repeated and did nothing",
  );
  assert.ok(entries("normal").every(({ version }) => version));
});

test("an alert that keeps failing holds up no other", async () => {
  await call("POST", "broken-1");
  await sleep(100);
  await call("POST", "after-broken");
  await untilCounted("after-broken");
  assert.deepEqual(await call("GET", "broken-1"), [200, '{"count":0,"counted":false}']);
  assert.ok(entries("broken-1").some(({ step }) => step === "failed"));
});

test("no log holds the secret", () => {
  assert.ok(!output().includes(secret));
});
