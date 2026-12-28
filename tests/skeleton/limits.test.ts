// A store that refuses every change for a while, in Cloudflare's own runtime on this machine (KEEP-8).
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { address, bot, clean, connect, hook, output, printed, recent, senders, start } from "./runtime.ts";
import { pretendTelegram } from "./telegram.ts";

const alex = 101;
const telegram = await pretendTelegram(bot.token);

before(async () => {
  await start([`TELEGRAM_URL:${telegram.url}`, "PLAN:step alex 10s"]);
  await hook(telegram);
  await connect(telegram, "alex", alex);
});
after(async () => {
  await clean();
  telegram.close();
});

let calls = 0;

/** Each call comes from the next sender, so that none reaches its limit. */
async function call(method: string, key: string): Promise<[number, string]> {
  const authorization = `Bearer ${senders[(calls += 1) % senders.length]?.secret ?? ""}`;
  const body = method === "POST" ? "A made-up alert" : null;
  const reply = await fetch(`${address()}/pager/${key}`, { method, headers: { authorization }, body });
  return [reply.status, await reply.text()];
}

const sent = (key: string) =>
  telegram.messages.filter(({ text }) => new RegExp(`[Aa]lert ${key}(?![\\w-])`).test(text));

async function check(): Promise<void> {
  assert.equal((await fetch(`${address()}/__scheduled?cron=*+*+*+*+*`)).status, 200);
}

test("a sender whose alert can't be saved is told why and what to do, and nobody is contacted", async () => {
  // The store of the first one refuses every change. The object that counts the second one can't start.
  const refused = [`full-0-${Date.now() + 60_000}`, "uncounted-1"];
  for (const key of refused) {
    const [status, reason] = await call("POST", key);
    assert.equal(status, 500);
    assert.match(reason, /isn't accepted.* full.* 00:00 UTC.*another way/);
    assert.equal((await call("GET", key))[0], 404, "nothing was saved");
  }
  await printed(/"alert_id":"full-0-\d+","event":"pager","step":"request failed","error":".*SQLITE_FULL/);
  await printed(/"alert_id":"uncounted-1","event":"senders","step":"request failed"/);
  await sleep(1000);
  assert.deepEqual(refused.flatMap(sent), []);
});

test("while the store refuses no message is repeated, and afterwards every open alert goes on", async (t) => {
  const from = Date.now() + 9_000;
  const until = from + 16_000;
  const alone = `full-${from}-${until}-alone`;
  // Alex is asked again after ten seconds, which is when the store refuses.
  telegram.refusing.add(alex);
  assert.equal((await call("POST", alone))[0], 200);
  for (let tries = 0; tries < 20 && !(await call("GET", alone))[1].includes('"refused"'); tries += 1) await sleep(250);
  telegram.refusing.delete(alex);
  // These never get an alarm, as after Cloudflare has given up on it. Only the check can move them.
  const lost = Array.from({ length: 45 }, (_, at) => `lost-full-${from}-${until}-${at}`);
  const accepted = await Promise.all(lost.map((key) => call("POST", key)));
  assert.ok(accepted.every(([status]) => status === 200));
  assert.ok(Date.now() < from, `the alerts were accepted before the store refused\n${recent()}`);

  await sleep(from - Date.now());
  for (; Date.now() < until - 4000; await sleep(2000)) await check();
  await printed(/"event":"check","step":"check failed","error":".*SQLITE_FULL/);
  await printed(new RegExp(`"alert_id":"${alone}","event":"pager","step":"alarm failed","error":".*SQLITE_FULL`));
  assert.deepEqual([alone, ...lost].flatMap(sent), [], "nothing goes out that can't be saved");

  assert.ok(Date.now() < until, "all of this happened while the store refused");
  await sleep(until - Date.now());
  const waiting = () => lost.filter((key) => sent(key).length === 0).length;
  const left: number[] = [];
  for (let checks = 0; checks < 2; checks += 1) {
    await check();
    for (let tries = 0; tries < 12 && waiting() > (checks === 0 ? 6 : 0); tries += 1) await sleep(250);
    left.push(waiting());
  }
  t.diagnostic(
    `${left.join(" and ")} of 45 were left after each check, ${Date.now() - until} ms after the store worked`,
  );
  assert.ok((left[0] ?? 0) >= 5, "one check wakes at most 40");
  assert.equal(left[1], 0, "the second check wakes the rest");
  for (let tries = 0; tries < 60 && sent(alone).length === 0; tries += 1) await sleep(500);
  assert.ok(sent(alone).length > 0, recent());
  assert.ok(!output().includes("A made-up alert"));
});
