// One fake alert from end to end, in Cloudflare's own runtime on this machine (SKL-1 to SKL-4, SKL-6, SKL-8).
import assert from "node:assert/strict";
import { type ChildProcess, spawn, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { folder, wrangler } from "../../tools/worker.mjs";

const secret = randomBytes(24).toString("hex");
const store = mkdtempSync(join(tmpdir(), "bellrope-"));
const counted = '{"count":1,"counted":true}';
let log = "";
let url = "";
let runtime: ChildProcess | undefined;

async function freePort(): Promise<number> {
  const server = createServer().listen(0, "127.0.0.1");
  await new Promise((done) => server.once("listening", done));
  const address = server.address();
  await new Promise((done) => server.close(done));
  if (address === null || typeof address === "string") throw new Error("no free port");
  return address.port;
}

async function start(): Promise<void> {
  const port = await freePort();
  url = `http://127.0.0.1:${port}`;
  const secrets = join(store, "secrets.env");
  writeFileSync(secrets, `ALERT_SECRET=${secret}\n`);
  const args = ["dev", "--ip", "127.0.0.1", "--port", String(port), "--persist-to", store, "--env-file", secrets];
  const env = { ...process.env, BELLROPE_FAULTS: "true", WRANGLER_SEND_METRICS: "false" };
  const child = spawn(process.execPath, [wrangler, ...args, "--show-interactive-dev-session=false"], {
    cwd: folder,
    env,
    detached: process.platform !== "win32",
  });
  runtime = child;
  for (const stream of [child.stdout, child.stderr]) stream.on("data", (text: Buffer) => (log += text.toString()));
  for (let tries = 0; tries < 600 && child.exitCode === null; tries += 1) {
    try {
      await fetch(url);
      return;
    } catch {
      await sleep(500);
    }
  }
  throw new Error(`The local runtime did not start:\n${log.slice(-3000)}`);
}

/** Stops the runtime at once, without letting it finish anything. */
async function kill(): Promise<void> {
  const child = runtime;
  if (!child?.pid || child.exitCode !== null || child.signalCode !== null) return;
  const gone = new Promise((done) => child.once("exit", done));
  if (process.platform === "win32") spawnSync("taskkill", ["/T", "/F", "/PID", String(child.pid)]);
  else process.kill(-child.pid, "SIGKILL");
  await gone;
}

async function call(method: string, id: string, authorization = `Bearer ${secret}`): Promise<[number, string]> {
  const reply = await fetch(`${url}/alerts/${id}`, { method, headers: authorization ? { authorization } : {} });
  return [reply.status, await reply.text()];
}

async function untilCounted(id: string): Promise<void> {
  for (let tries = 0; tries < 60; tries += 1) {
    if ((await call("GET", id))[1] === counted) return;
    await sleep(500);
  }
  assert.fail(`${id} was not counted within 30 seconds\n${log.slice(-3000)}`);
}

const entries = (id: string): { step?: string; version?: string }[] =>
  log
    .split("\n")
    .filter((line) => line.includes(`"alert_id":"${id}"`))
    .map((line) => JSON.parse(line.slice(line.indexOf("{"), line.lastIndexOf("}") + 1)) as { step?: string });

before(start);
after(async () => {
  await kill();
  rmSync(store, { recursive: true, force: true, maxRetries: 5 });
});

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

test("no log holds the secret", () => {
  assert.ok(!log.includes(secret));
});
