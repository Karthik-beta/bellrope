// The engine from end to end, in Cloudflare's own runtime on this machine, with a pretend Telegram.
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { planVariable } from "../../tools/worker.mjs";
import { address, bot, clean, connect, hook, kill, output, printed, recent, senders, start } from "./runtime.ts";
import { pretendTelegram } from "./telegram.ts";

type State = { status: string; round: number; step: number; history: { what: string; step: number; at_ms: number }[] };

const [alex, sam] = [101, 102];
const telegram = await pretendTelegram(bot.token);
let vars: string[] = [];
const plans = mkdtempSync(join(tmpdir(), "bellrope-plan-"));

function planFile(name: string, text: string): string {
  const file = join(plans, name);
  writeFileSync(file, text);
  return file;
}

before(async () => {
  const plan = planVariable(planFile("good.txt", "# Made-up people\nstep alex 10s\nstep sam 10s # the last one\n"));
  vars = [plan, `TELEGRAM_URL:${telegram.url}`];
  await start(vars);
  await hook(telegram);
  await connect(telegram, "alex", alex);
  await connect(telegram, "sam", sam);
});
after(async () => {
  await clean();
  rmSync(plans, { recursive: true });
  telegram.close();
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
  throw new Error(`${id} is ${JSON.stringify(state)}\n${recent()}`);
}

const ended = ({ status }: State) => status === "unanswered";
const sent = (id: string) => telegram.messages.filter(({ text }) => new RegExp(`[Aa]lert ${id}(?![\\w-])`).test(text));
/** Who got the messages about an alert, in order. */
const chats = (id: string) => sent(id).map(({ chat_id }) => chat_id);
const isLast = ({ text }: { text: string }) => text.includes("Nobody answered");
const events = ({ history }: State) => history.map(({ what, step }) => `${what} ${String(step)}`);

test("the same key a hundred times at once is one alert", async () => {
  const replies = await Promise.all(Array.from({ length: 100 }, () => call("POST", "busy")));
  const round = replies[0]?.[1].round ?? 0;
  assert.ok(round > 0 && round <= Date.now(), "the first round is the time");
  assert.ok(replies.every(([status, state]) => status === 200 && state.status === "open" && state.round === round));
  await until("busy", ({ history }) => history.length > 1);
  assert.deepEqual(chats("busy"), [alex]);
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
  for (let tries = 0; tries < 20 && sent("normal").length < 4; tries += 1) await sleep(250);
  assert.deepEqual(chats("normal"), [alex, sam, alex, sam]);
  assert.deepEqual(sent("normal").map(isLast), [false, false, true, true]);
});

test("an alarm that is repeated after a failure does nothing twice", async () => {
  // For this key, the run that ends the first step fails once, just after it saved the alert.
  await call("POST", "repeat-1");
  const state = await until("repeat-1", ended);
  await printed(/"alert_id":"repeat-1","event":"pager","step":"alarm failed","error":".*after saving/);
  assert.deepEqual(events(state), ["opened 0", "taken 0", "timed out 0", "taken 1", "timed out 1"]);
  for (let tries = 0; tries < 20 && sent("repeat-1").length < 4; tries += 1) await sleep(250);
  assert.deepEqual(chats("repeat-1"), [alex, sam, alex, sam]);
  assert.deepEqual(sent("repeat-1").map(isLast), [false, false, true, true]);
});

test("a refused message leads to the next step at once", async () => {
  telegram.refusing.add(alex);
  await call("POST", "refused");
  const state = await until("refused", ({ history }) => history.length > 2);
  telegram.refusing.delete(alex);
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
  assert.deepEqual(chats("over"), [alex]);
  assert.equal((await call("POST", "over"))[1].round, first.round + 1);
  await call("POST", "over/resolve");
});

test("only the latest history is shown, in order", async () => {
  // Two lines for each start, and here twenty are shown.
  for (let starts = 0; starts < 11; starts += 1) {
    await call("POST", "often");
    await call("POST", "often/resolve");
  }
  const [, { history }] = await call("GET", "often");
  assert.equal(history.length, 20);
  assert.equal(history.at(-1)?.what, "resolved");
  assert.ok(history.every(({ at_ms }, index) => at_ms >= (history[index - 1]?.at_ms ?? 1)));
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
  const waiting = () => lost.filter((id) => !sent(id).some(isLast));
  for (let runs = 0; runs < 60 && waiting().length > 0; runs += 1) {
    await check();
    await sleep(1000);
  }
  assert.deepEqual(waiting(), []);
  assert.deepEqual([...new Set(chats("lost-0"))], [alex, sam]);
  await printed(/"alert_id":"damaged-1","event":"check","step":"not woken"/);
});

test("an alert that starts again stays on the list, although the end of its last round arrives later", async () => {
  // This key never gets an alarm, and what takes it off the list arrives three seconds late.
  const [, first] = await call("POST", "lost-slow-1");
  await call("POST", "lost-slow-1/resolve");
  const held = /"alert_id":"lost-slow-1","event":"check","step":"held back"/;
  // The list hears that the alert has ended when its timer runs, up to ten seconds later.
  for (let runs = 0; runs < 60 && !held.test(output()); runs += 1) {
    void check();
    await sleep(500);
  }
  const [status, again] = await call("POST", "lost-slow-1");
  assert.deepEqual([status, again.status, again.round], [200, "open", first.round + 1]);
  await sleep(4000);
  for (let runs = 0; runs < 10 && chats("lost-slow-1").length === 0; runs += 1) {
    await check();
    await sleep(1000);
  }
  assert.deepEqual(chats("lost-slow-1"), [alex], "the check each minute still knows it");
  await call("POST", "lost-slow-1/resolve");
});

test("nothing goes out about an alert that moved on while the run waited for the list of people", async () => {
  // For these keys, a run gets the list three seconds late.
  const held = /"alert_id":"slow-people-1","event":"pager","step":"held back"/;
  await call("POST", "slow-people-1");
  for (let tries = 0; tries < 40 && !held.test(output()); tries += 1) await sleep(100);
  const [status] = await call("POST", "slow-people-1/resolve");
  assert.equal(status, 200);
  await call("POST", "slow-people-2");
  await until("slow-people-2", ended);
  // The last message is due, and the same key starts again before it goes out.
  const [, again] = await call("POST", "slow-people-2");
  assert.equal(again.status, "open");
  await sleep(4000);
  assert.deepEqual(chats("slow-people-1"), [], "nobody is contacted after the answer");
  assert.deepEqual(sent("slow-people-2").filter(isLast), [], "nobody hears that nobody answered");
  await call("POST", "slow-people-2/resolve");
});

test("a heartbeat goes out only when it is set, and only after a check that could use storage", async () => {
  const beats: string[] = [];
  let status = 200;
  const service = createServer((request, response) => {
    beats.push(`${request.method ?? ""} ${request.url ?? ""}`);
    if (status > 0) response.writeHead(status).end();
  });
  await new Promise<void>((done) => service.listen(0, "127.0.0.1", done));
  const received = async (count: number) => {
    for (let tries = 0; tries < 20 && beats.length < count; tries += 1) await sleep(250);
    await sleep(500);
    assert.deepEqual(beats, Array(count).fill("GET /made-up-address"));
  };
  try {
    await check();
    await received(0);
    await kill();
    const url = `http://127.0.0.1:${String((service.address() as AddressInfo).port)}/made-up-address`;
    await start([...vars, `HEARTBEAT_URL:${url}`]);
    await check();
    await received(1);

    // While this alert is open, the check can't use its storage.
    await call("POST", "unchecked-1");
    await check();
    await printed(/"event":"check","step":"check failed"/);
    await received(1);
    await call("POST", "unchecked-1/resolve");

    // The list hears that the alert has ended when its timer runs, up to ten seconds later.
    status = 500;
    for (let tries = 0; tries < 30 && beats.length < 2; tries += 1) {
      await check();
      await sleep(500);
    }
    await received(2);
    await printed(/"event":"check","step":"no heartbeat","error":"status 500"/);

    // A service that never answers doesn't keep a late alert waiting.
    status = 0;
    await call("POST", "lost-beat");
    await sleep(1500);
    void check();
    for (let tries = 0; tries < 20 && sent("lost-beat").length === 0; tries += 1) await sleep(250);
    assert.deepEqual(chats("lost-beat"), [alex]);
    await printed(/"event":"check","step":"no heartbeat","error":"no answer"/);
    await call("POST", "lost-beat/resolve");
    const entries = output()
      .split("\n")
      .filter((line) => line.includes('"event":'));
    assert.ok(entries.every((line) => !line.includes("made-up-address")));

    await kill();
    const already = output().length;
    await start([...vars, "HEARTBEAT_URL:off"]);
    await check();
    await received(3);
    assert.doesNotMatch(output().slice(already), /no heartbeat/, "it doesn't even try");
  } finally {
    service.closeAllConnections();
    service.close();
  }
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
  await printed(/"alert_id":"new","event":"pager","step":"bad plan","error":"line 2: /);
  assert.deepEqual(events(await until("kept", ended)), [
    "opened 0",
    "taken 0",
    "timed out 0",
    "taken 1",
    "timed out 1",
  ]);
});
