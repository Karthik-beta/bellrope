// What a sender may do, in Cloudflare's own runtime on this machine (SEND-4 to SEND-6).
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { address, bot, clean, connect, hook, kill, output, senders, start } from "./runtime.ts";
import { pretendTelegram } from "./telegram.ts";

type State = { status: string; round: number; text: string };

const [old, replacement, other, busy] = senders.map(({ secret }) => secret) as [string, string, string, string];
const text = 'The made-up disk "D:\\" is full \u{1f514}\n';
const telegram = await pretendTelegram(bot.token);
// Long enough to stay open.
const vars = [`TELEGRAM_URL:${telegram.url}`, "PLAN:step alex 10m"];

const send = (method: string, path: string, secret: string, body: BodyInit | null = null): Promise<Response> =>
  fetch(`${address()}/pager/${path}`, {
    method,
    headers: { authorization: `Bearer ${secret}` },
    body,
    ...(body instanceof ReadableStream ? { duplex: "half" } : {}),
  });

async function state(reply: Response): Promise<State> {
  assert.equal(reply.status, 200);
  return (await reply.json()) as State;
}

const works = async (secret: string): Promise<number> => (await send("GET", "disk", secret)).status;

/** A body that is too long, and doesn't say so in a header. */
const streamed = (): ReadableStream => new Blob(["a".repeat(50_000)]).stream().pipeThrough(new TransformStream());

before(async () => {
  await start(vars);
  await hook(telegram);
});
after(async () => {
  await clean();
  telegram.close();
});

// The first test, because the others need alex.
test("an alert that nobody can get isn't accepted", async () => {
  const reply = await send("POST", "nobody", other, text);
  assert.equal(reply.status, 500);
  assert.match(await reply.text(), /nobody in the plan is connected, so nothing was accepted/);
  assert.equal((await send("GET", "nobody", other)).status, 404);
  await connect(telegram, "alex", 101);
  assert.equal((await send("POST", "nobody", other, text)).status, 200);
});

test("the text is saved with the alert, joining keeps the first one, and a new round takes the new one", async () => {
  const first = await state(await send("POST", "disk", other, text));
  assert.equal(first.text, text);
  assert.equal((await state(await send("POST", "disk", other, "Another text"))).text, text);
  await kill();
  await start(vars);
  assert.equal((await state(await send("GET", "disk", other))).text, text);
  assert.equal((await state(await send("POST", "disk/resolve", other))).status, "resolved");
  const again = await state(await send("POST", "disk", other, "Another text"));
  assert.deepEqual([again.round, again.text], [first.round + 1, "Another text"]);
});

test("a refused request says why and saves nothing", async () => {
  const cases: [string, string, BodyInit | null, number, RegExp][] = [
    ["secretless", "wrong", text, 401, /secret/],
    ["no-secret", "", text, 401, /secret/],
    ["same-length", "0".repeat(other.length), text, 401, /secret/],
    ["not_allowed", other, text, 400, /key/],
    ["", other, text, 400, /key/],
    ["missing", other, null, 400, /short text/],
    ["blank", other, " \n", 400, /short text/],
    ["unreadable", other, new Uint8Array([0xff, 0xfe]), 400, /UTF-8/],
    ["long", other, "a".repeat(3001), 413, /3000/],
    ["streamed", other, streamed(), 413, /3000/],
    ["poked/wake", other, text, 404, /not found/],
  ];
  for (const [path, secret, body, status, reason] of cases) {
    const reply = await send("POST", path, secret, body);
    assert.equal(reply.status, status, path);
    assert.match(await reply.text(), reason);
    if (status !== 400 || reason.source !== "key") {
      assert.equal((await send("GET", path.replace("/wake", ""), other)).status, 404, `${path} saved nothing`);
    }
  }
});

test("a sender over its limit waits, can still read and resolve, and stops no other", async () => {
  const replies = await Promise.all(Array.from({ length: 30 }, (_, at) => send("POST", `busy-${at}`, busy, text)));
  const statuses = replies.map(({ status }) => status);
  assert.deepEqual(
    [200, 429].map((wanted) => statuses.filter((status) => status === wanted).length),
    [25, 5],
  );
  const refused = statuses.indexOf(429);
  const wait = Number(replies[refused]?.headers.get("retry-after"));
  assert.ok(wait > 0 && wait <= 144, `${wait} seconds`);
  assert.match((await replies[refused]?.text()) ?? "", /Try again in \d+ seconds/);
  assert.equal((await send("GET", `busy-${refused}`, busy)).status, 404, "nothing was saved");
  const accepted = `busy-${statuses.indexOf(200)}`;
  assert.equal((await state(await send("GET", accepted, busy))).status, "open");
  assert.equal((await state(await send("POST", `${accepted}/resolve`, busy))).status, "resolved");
  assert.equal((await send("POST", "calm", other, text)).status, 200);
  await kill();
  await start(vars);
  assert.equal((await send("POST", "busy-later", busy, text)).status, 429, "a restart doesn't forget the count");
});

test("a secret is replaced without stopping the other sender, and a malformed list refuses everyone", async () => {
  assert.deepEqual([await works(old), await works(replacement), await works(other)], [200, 200, 200]);
  await kill();
  await start(vars, `steady ${replacement}\nsender-0 ${other}`);
  assert.deepEqual([await works(old), await works(replacement), await works(other)], [401, 200, 200]);
  await kill();
  await start(vars, `steady ${replacement}\nsender-0 ${other} ${old}`);
  assert.deepEqual([await works(old), await works(replacement), await works(other)], [500, 500, 500]);
  assert.match(output(), /"event":"senders","step":"refused","error":"SENDERS: line 2 isn't a name and a secret"/);
});

test("no log holds a secret or a text", () => {
  for (const hidden of [...senders.map(({ secret }) => secret), "made-up disk", "Another text"]) {
    assert.ok(!output().includes(hidden));
  }
});
