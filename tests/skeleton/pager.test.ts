// The engine from end to end, in Cloudflare's own runtime on this machine, with a pretend channel.
import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:http";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { planVariable } from "../../tools/worker.mjs";
import { address, clean, kill, output, senders, start } from "./runtime.ts";

type State = { status: string; round: number; step: number; history: { what: string; step: number; at_ms: number }[] };
type Message = { alert: string; round?: number; step?: number; unanswered?: boolean };

const messages: Message[] = [];
const channel = createServer((request, response) => {
  let body = "";
  request.on("data", (part: Buffer) => (body += part.toString()));
  request.on("end", () => {
    const message = JSON.parse(body) as Message;
    messages.push(message);
    // This alert's first step is refused, and every other message is taken.
    response.writeHead(message.alert === "refused" && message.step === 0 ? 500 : 200).end();
  });
});
let vars: string[] = [];
const plans = mkdtempSync(join(tmpdir(), "bellrope-plan-"));

function planFile(name: string, text: string): string {
  const file = join(plans, name);
  writeFileSync(file, text);
  return file;
}

before(async () => {
  await once(channel.listen(0, "127.0.0.1"), "listening");
  const { port } = channel.address() as AddressInfo;
  const plan = planVariable(planFile("good.txt", "# Made-up people\nstep alex 10s\nstep sam 10s # the last one\n"));
  vars = [plan, `CHANNEL_URL:http://127.0.0.1:${port}`];
  await start(vars);
});
after(async () => {
  await clean();
  rmSync(plans, { recursive: true });
  channel.close();
});

let calls = 0;

/** Each call comes from the next sender, so that none reaches its limit. */
async function call(method: string, path: string, given?: string): Promise<[number, State]> {
  const authorization = given ?? `Bearer ${senders[(calls += 1) % senders.length]?.secret ?? ""}`;
  const body = method === "POST" ? "A made-up alert" : null;
  const reply = await fetch(`${address()}/pager/${path}`, { method, headers: { authorization }, body });
  const text = await reply.text();
  return [reply.status, (reply.ok ? JSON.parse(text) : {}) as State];
}

async function until(id: string, ready: (state: State) => boolean): Promise<State> {
  let state: State | undefined;
  for (let tries = 0; tries < 60; tries += 1) {
    [, state] = await call("GET", id);
    if (ready(state)) return state;
    await sleep(500);
  }
  throw new Error(`${id} is ${JSON.stringify(state)}\n${output().slice(-3000)}`);
}

const ended = ({ status }: State) => status === "unanswered";
const sent = (id: string) => messages.filter(({ alert }) => alert === id);
const steps = (id: string) => sent(id).map(({ step }) => step);
const events = ({ history }: State) => history.map(({ what, step }) => `${what} ${String(step)}`);

test("the same key a hundred times at once is one alert", async () => {
  const replies = await Promise.all(Array.from({ length: 100 }, () => call("POST", "busy")));
  const round = replies[0]?.[1].round ?? 0;
  assert.ok(round > 0 && round <= Date.now(), "the first round is the time");
  assert.ok(replies.every(([status, state]) => status === 200 && state.status === "open" && state.round === round));
  await until("busy", ({ history }) => history.length > 1);
  assert.deepEqual(steps("busy"), [0]);
  await call("POST", "busy/resolve");
});

test("an alert survives a forced restart, reaches every step, and ends with one last message", async () => {
  assert.equal((await call("POST", "normal"))[0], 200);
  await until("normal", ({ history }) => history.length > 1);
  await kill();
  await start(vars);
  const state = await until("normal", ended);
  assert.deepEqual(events(state), ["opened 0", "taken 0", "timed out 0", "taken 1", "timed out 1"]);
  assert.ok(state.history.every(({ at_ms }, index) => at_ms >= (state.history[index - 1]?.at_ms ?? 1)));
  await sleep(500);
  const { round } = state;
  assert.deepEqual(sent("normal").slice(0, 2), [
    { alert: "normal", round, step: 0 },
    { alert: "normal", round, step: 1 },
  ]);
  assert.deepEqual(sent("normal").slice(2), [{ alert: "normal", unanswered: true }]);
});

test("a refused message leads to the next step at once", async () => {
  await call("POST", "refused");
  const state = await until("refused", ({ history }) => history.length > 2);
  assert.deepEqual(events(state), ["opened 0", "refused 0", "taken 1"]);
  const [opened, , taken] = state.history;
  assert.ok((taken?.at_ms ?? Infinity) - (opened?.at_ms ?? 0) < 10_000, "nobody waited for the timer");
  await call("POST", "refused/resolve");
});

test("a resolved alert contacts nobody else, and its key can start again", async () => {
  await call("POST", "over");
  await until("over", ({ history }) => history.length > 1);
  const [, first] = await call("POST", "over/resolve");
  assert.equal(first.status, "resolved");
  await sleep(11_000);
  assert.deepEqual(steps("over"), [0]);
  assert.equal((await call("POST", "over"))[1].round, first.round + 1);
  await call("POST", "over/resolve");
});

test("an alert that ended is deleted, and its old round never comes back", async () => {
  // For this key, almost all of the 30 days have already passed.
  const [, first] = await call("POST", "old-1");
  await until("old-1", ({ history }) => history.length > 1);
  assert.equal((await call("POST", "old-1/resolve"))[0], 200);
  const deleted = /"alert_id":"old-1","event":"pager","step":"deleted","error":"(\d+) left"/;
  for (let tries = 0; tries < 40 && !deleted.test(output()); tries += 1) await sleep(500);
  assert.equal(deleted.exec(output())?.[1], "0", "nothing at all is left in its storage");
  assert.equal((await call("GET", "old-1"))[0], 404);
  const [, again] = await call("POST", "old-1");
  assert.ok(again.round > first.round + 1);
  assert.equal(again.history[0]?.what, "opened");
  assert.equal(again.history.filter(({ what }) => what === "resolved").length, 0, "the old history is gone");
  await call("POST", "old-1/resolve");
});

async function check(): Promise<void> {
  assert.equal((await fetch(`${address()}/__scheduled?cron=*+*+*+*+*`)).status, 200);
}

test("the check each minute delivers an alert whose timers are lost, among a hundred with a damaged one", async () => {
  // These never get an alarm, so only the check can move them.
  const lost = Array.from({ length: 99 }, (_, at) => `lost-${at}`);
  await Promise.all([...lost, "damaged-1"].map((id) => call("POST", id)));
  await until("damaged-1", () => output().includes('"alert_id":"damaged-1","event":"pager","step":"alarm failed"'));
  assert.equal((await call("GET", "damaged-1"))[0], 500);
  assert.equal(sent("lost-0").length, 0, "without the check, nothing happens");
  const waiting = () => lost.filter((id) => !sent(id).some(({ unanswered }) => unanswered));
  for (let runs = 0; runs < 60 && waiting().length > 0; runs += 1) {
    await check();
    await sleep(1000);
  }
  assert.deepEqual(waiting(), []);
  assert.deepEqual([...new Set(steps("lost-0"))].slice(0, 2), [0, 1]);
  assert.match(output(), /"alert_id":"damaged-1","event":"check","step":"not woken"/);
});

test("a wrong secret, a wrong key and an unknown alert are refused", async () => {
  assert.equal((await call("POST", "secretless", "Bearer wrong"))[0], 401);
  assert.equal((await call("GET", "secretless"))[0], 404);
  assert.equal((await call("POST", "secretless/resolve"))[0], 404);
  assert.equal((await call("POST", "not_allowed"))[0], 400);
  assert.equal((await call("DELETE", "busy"))[0], 405);
  assert.ok(senders.every(({ secret }) => !output().includes(secret)));
});

test("a bad plan can't be deployed", () => {
  assert.throws(() => planVariable(planFile("bad.txt", "step alex 10s\nstep Sam 10s\n")), /can't be used/);
});

// The last test, because it leaves the bad plan behind.
test("a bad plan refuses new alerts with the line, and an open alert goes on with its own plan", async () => {
  const [, first] = await call("POST", "kept");
  await until("kept", ({ history }) => history.length > 1);
  await kill();
  await start(["PLAN:step alex 10s\nstep Sam 10s\nrepeat 9", ...vars.slice(1)]);
  // First, because its second step lasts only ten seconds.
  const [status, state] = await call("POST", "kept");
  assert.deepEqual([status, state.status, state.round], [200, "open", first.round]);
  const reply = await fetch(`${address()}/pager/new`, {
    method: "POST",
    headers: { authorization: `Bearer ${senders[0]?.secret ?? ""}` },
    body: "A made-up alert",
  });
  assert.equal(reply.status, 500);
  assert.match(await reply.text(), /the plan is wrong, so nothing was accepted: line 2: a name has .*; line 3: /);
  assert.equal((await call("GET", "new"))[0], 404);
  assert.match(output(), /"alert_id":"new","event":"pager","step":"bad plan","error":"line 2: /);
  assert.deepEqual(events(await until("kept", ended)), [
    "opened 0",
    "taken 0",
    "timed out 0",
    "taken 1",
    "timed out 1",
  ]);
});
