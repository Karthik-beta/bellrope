// Telegram from end to end, in Cloudflare's own runtime on this machine, with a pretend Telegram (TEL-1 to TEL-6, PLAN-5).
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import {
  address,
  asOwner,
  bot,
  clean,
  connect,
  hook,
  invite,
  kill,
  output,
  owner,
  printed,
  recent,
  senders,
  start,
} from "./runtime.ts";
import { type Message, pretendTelegram } from "./telegram.ts";

type State = { status: string; round: number; history: { what: string; step: number }[] };

const [alex, sam, stranger, kim] = [4_503_599_627_001, 4_503_599_627_002, 4_503_599_627_003, 4_503_599_627_004];
const text = "The made-up *disk* is full";
const telegram = await pretendTelegram(bot.token);
const plan = (...lines: string[]) => [`PLAN:${lines.join("\n")}`, `TELEGRAM_URL:${telegram.url}`];
// Nobody called ghost ever connects.
const usual = plan("step ghost 10m", "step alex 10s", "step sam 10m");
const codes: string[] = [];

async function restart(vars: string[]): Promise<void> {
  await kill();
  await start(vars);
  await hook(telegram);
}

before(async () => {
  await start(usual);
  await hook(telegram);
  // Here and not in a test, so that each test can also run alone.
  codes.push(await connect(telegram, "alex", alex), await connect(telegram, "sam", sam));
});
after(async () => {
  await clean();
  telegram.close();
});

async function call(method: string, path: string): Promise<State> {
  const authorization = `Bearer ${senders[0]?.secret ?? ""}`;
  const body = method === "POST" ? text : null;
  const reply = await fetch(`${address()}/pager/${path}`, { method, headers: { authorization }, body });
  assert.equal(reply.status, 200, path);
  return (await reply.json()) as State;
}

/** Waits until something is there. */
async function until<T>(what: string, find: () => T | undefined | Promise<T | undefined>): Promise<T> {
  for (let tries = 0; tries < 80; tries += 1) {
    const found = await find();
    if (found !== undefined) return found;
    await sleep(250);
  }
  throw new Error(`${what} didn't come: ${JSON.stringify(telegram.messages.slice(-3))}\n${recent()}`);
}

const about = (key: string, chat: number) =>
  telegram.messages.filter((sent) => sent.chat_id === chat && new RegExp(`[Aa]lert ${key}(?![\\w-])`).test(sent.text));
const message = (key: string, chat: number): Promise<Message> =>
  until(`the message about ${key}`, () => about(key, chat).at(-1));
const shows = (sent: Message, note: string) =>
  until(note, () => (sent.text === `${text}\n\n${note}` ? true : undefined));
const labels = (sent: Message) => sent.reply_markup?.inline_keyboard.flat().map((button) => button.text);
const events = ({ history }: State) => history.map(({ what, step }) => `${what} ${String(step)}`);

/** The last messages about the alert `last`, and how often Telegram refused one of its messages. */
const last = (chat: number) => about("last", chat).filter((sent) => sent.text.includes("Nobody answered alert last"));
const refusals = () => output().match(/"alert_id":"last",.*"sendMessage got status 429"/g)?.length ?? 0;

test("only the owner makes a code, and only a code connects someone, once", async () => {
  const already = telegram.messages.length;
  for (const wrong of ["", "wrong", senders[0]?.secret ?? ""]) assert.equal((await invite("kim", wrong))[0], 401);
  assert.equal((await invite("Not a name"))[0], 400);
  const [status, code] = await invite("kim");
  assert.equal(status, 200);
  assert.match(code, /^[0-9A-Z]{16}$/);
  codes.push(code);
  assert.equal(await telegram.write(stranger, "hello"), 200);
  assert.equal(await telegram.write(kim, `/start ${code}`), 200);
  assert.equal(await telegram.write(stranger, code), 200);
  assert.deepEqual(
    telegram.messages
      .slice(already)
      .map(({ chat_id, text: said }) => [chat_id, said.startsWith("This is a test message.")]),
    [[kim, true]],
  );
});

test("a request without the agreed secret is refused", async () => {
  for (const secret of ["", "wrong"]) {
    const headers = { "x-telegram-bot-api-secret-token": secret };
    const reply = await fetch(`${address()}/telegram`, { method: "POST", headers, body: "{}" });
    assert.equal(reply.status, 401);
  }
});

test("two people get the alert, a stranger can't answer, and every message shows who did", async (t) => {
  // Also after a failure, so that the next tests don't fail for it.
  t.after(() => restart(usual));
  await call("POST", "disk");
  // Who hasn't connected counts as refused, so nobody waits those ten minutes.
  const first = await message("disk", alex);
  assert.equal(first.text, `${text}\n\nAlert disk`);
  assert.deepEqual(labels(first), ["Acknowledge", "Resolve"]);
  await printed(/"alert_id":"disk","event":"pager","step":"not connected","error":"step 0"/);
  // A stop before this is saved sends the message again, and then only the second one shows the answer.
  await until("the saved message", async () =>
    events(await call("GET", "disk")).includes("taken 1") ? true : undefined,
  );
  // The open alert goes on with the people that it started with (PLAN-2).
  await restart(plan("step ghost 10m"));
  const second = await message("disk", sam);
  assert.deepEqual(await telegram.press(second, "Resolve", stranger), [
    200,
    "You aren't in the plan of this alert. Nothing changed.",
  ]);
  assert.equal((await call("GET", "disk")).status, "open");

  assert.deepEqual(await telegram.press(second, "Acknowledge"), [200, "You acknowledged this alert."]);
  for (const sent of [first, second]) {
    await shows(sent, "Alert disk: acknowledged by sam");
    assert.deepEqual(labels(sent), ["Resolve"]);
  }
  assert.deepEqual(await telegram.press(first, "Resolve"), [200, "You resolved this alert."]);
  for (const sent of [first, second]) {
    await shows(sent, "Alert disk: resolved by alex");
    assert.equal(labels(sent), undefined);
  }
  assert.deepEqual(events(await call("GET", "disk")), [
    "opened 0",
    "refused 0",
    "taken 1",
    "timed out 1",
    "taken 2",
    "acknowledged 2",
    "resolved 2",
  ]);
});

test("a button works when it is the first thing that wakes an alert", async (t) => {
  t.after(() => restart(usual));
  await restart(plan("step alex 10m"));
  await call("POST", "asleep");
  const sent = await message("asleep", alex);
  await until("the saved message", async () =>
    events(await call("GET", "asleep")).includes("taken 0") ? true : undefined,
  );
  // Nothing is in memory after this, as when nobody answers for a few minutes.
  await restart(plan("step alex 10m"));
  assert.deepEqual(await telegram.press(sent, "Acknowledge"), [200, "You acknowledged this alert."]);
  await shows(sent, "Alert asleep: acknowledged by alex");
  // The same key again must still reach someone whose answer counts.
  await call("POST", "asleep");
  const again = await until("the next message", () => about("asleep", alex).find((other) => other !== sent));
  assert.deepEqual(await telegram.press(again, "Resolve"), [200, "You resolved this alert."]);
  await shows(again, "Alert asleep: resolved by alex");
});

test("a button from an earlier round changes nothing, and neither does one that Bellrope didn't make", async () => {
  await call("POST", "again");
  const sent = await message("again", alex);
  const old = structuredClone(sent);
  await call("POST", "again/resolve");
  await shows(sent, "Alert again: resolved by the sender");
  const { round } = await call("POST", "again");
  const nothing = [200, "This button is from an earlier alert. Nothing changed."];
  assert.deepEqual(await telegram.press(old, "Resolve"), nothing);
  // The first character says which answer it is, and the next ones are the alert's address.
  const data = old.reply_markup?.inline_keyboard[0]?.[1]?.callback_data ?? "";
  for (const forged of ["made up", `${data.slice(0, 10)}AAAA${data.slice(14)}`]) {
    const reply_markup = { inline_keyboard: [[{ text: "Resolve", callback_data: forged }]] };
    assert.deepEqual(await telegram.press({ ...old, reply_markup }, "Resolve"), nothing);
  }
  const state = await call("GET", "again");
  assert.deepEqual([state.status, state.round], ["open", round]);
  await call("POST", "again/resolve");
});

test("an edit that fails undoes nothing, and an answer that comes twice counts once", async () => {
  await call("POST", "gone");
  const sent = await message("gone", alex);
  // Telegram doesn't know the message any more.
  telegram.messages.splice(telegram.messages.indexOf(sent), 1);
  assert.deepEqual(await telegram.press(sent, "Resolve"), [200, "You resolved this alert."]);
  await until("the log", () => /"alert_id":"gone",.*"editMessageText got status 400"/.exec(output()) ?? undefined);
  assert.deepEqual(await telegram.press(sent, "Resolve"), [200, "This alert is already resolved. Nothing changed."]);
  assert.equal((await call("GET", "gone")).history.filter(({ what }) => what === "resolved").length, 1);
});

test("no answer from Telegram within ten seconds counts as a refusal", async () => {
  telegram.silent.add(alex);
  await call("POST", "silent");
  // Also after a failure, so that the next test doesn't fail for it.
  await message("silent", sam).finally(() => telegram.silent.delete(alex));
  assert.deepEqual(events(await call("GET", "silent")).slice(0, 4), ["opened 0", "refused 0", "refused 1", "taken 2"]);
  await printed(/"alert_id":"silent",.*"sendMessage got no answer"/);
  await call("POST", "silent/resolve");
});

test("the check doesn't repeat a message that is still on its way, and the history has its result", async () => {
  const sent = () => telegram.ignored.filter((said) => said.includes("Alert slow")).length;
  telegram.silent.add(alex);
  try {
    await call("POST", "slow");
    await until("the message", () => sent() || undefined);
    // Late enough for the check to wake it.
    await sleep(1_500);
    assert.equal((await fetch(`${address()}/__scheduled?cron=*+*+*+*+*`)).status, 200);
    await printed(/"alert_id":"slow","event":"check","step":"woken late"/);
    assert.equal(sent(), 1);
    await call("POST", "slow/resolve");
    const history = await until("the result", async () => {
      const all = events(await call("GET", "slow"));
      return all.length > 3 ? all : undefined;
    });
    assert.deepEqual(history, ["opened 0", "refused 0", "resolved 1", "refused 1"]);
  } finally {
    telegram.silent.delete(alex);
  }
});

test("a plan repeats, and an acknowledged alert comes back until it is resolved", async () => {
  await restart(plan("step alex 10s", "repeat 2", "return after 10s"));
  await call("POST", "loop");
  const times = (count: number) =>
    until(`message ${String(count)} about loop`, () => about("loop", alex)[count - 1] && about("loop", alex).at(-1));
  const second = await times(2);
  assert.deepEqual(await telegram.press(second, "Acknowledge"), [200, "You acknowledged this alert."]);
  const back = await times(3);
  assert.deepEqual(await telegram.press(back, "Resolve"), [200, "You resolved this alert."]);
  assert.deepEqual(events(await call("GET", "loop")), [
    "opened 0",
    "taken 0",
    "timed out 0",
    "taken 1",
    "acknowledged 1",
    "opened 0",
    "taken 0",
    "resolved 0",
  ]);
  await sleep(11_000);
  assert.equal(about("loop", alex).length, 3, "a resolved alert doesn't come back");
});

test("the last message is repeated only for whoever hasn't got it", async () => {
  await restart(plan("step alex 10s", "step sam 10s"));
  await call("POST", "last");
  await message("last", sam);
  telegram.refusing.add(sam);
  await until("the last message", () => last(alex)[0]);
  // Here it is tried again every two seconds, and not every five minutes.
  await until("a second try", () => (refusals() > 1 ? true : undefined));
  telegram.refusing.delete(sam);
  await until("the last message", () => last(sam)[0]);
  await sleep(5000);
  assert.deepEqual([last(alex).length, last(sam).length], [1, 1]);
});

test("a removed person can't be reached or answer, until they connect again", async (t) => {
  t.after(async () => {
    await restart(usual);
    await connect(telegram, "sam", sam);
  });
  await restart(plan("step sam 10s", "step alex 10s", "step sam 10m", "step alex 10s"));
  for (const wrong of ["", senders[0]?.secret ?? ""]) {
    assert.equal((await asOwner("people", "", wrong))[0], 401);
    assert.equal((await asOwner("remove", "sam", wrong))[0], 401);
  }
  await call("POST", "leaver");
  const theirs = await message("leaver", sam);
  assert.deepEqual(await asOwner("remove", "sam"), [200, "removed"]);
  assert.deepEqual(await asOwner("remove", "sam"), [404, "sam isn't connected, so nothing was changed"]);
  const [, names] = await asOwner("people", "");
  assert.ok(names.includes('"alex"') && !names.includes('"sam"') && !names.includes(String(alex)), names);
  assert.deepEqual(await telegram.press(theirs, "Resolve"), [
    200,
    "You aren't in the plan of this alert. Nothing changed.",
  ]);
  const first = await message("leaver", alex);
  // Their next step counts as refused at once, so nobody waits those ten minutes.
  await until("the next message", () => about("leaver", alex).find((sent) => sent !== first));
  await until("the last message", () => about("leaver", alex).find((sent) => sent.text.includes("Nobody answered")));
  const happened = events(await call("GET", "leaver"));
  assert.ok(happened.includes("refused 2") && happened.includes("taken 3"), happened.join());
  assert.equal(about("leaver", sam).length, 1);
  codes.push(await connect(telegram, "sam", sam));
  assert.match((await asOwner("people", ""))[1], /"sam"/);
});

// The last test, because it reads the log of all the others.
test("no log holds a token, a secret, a code, a chat number, a name or a text", async () => {
  // An address where nobody answers, because the error of such a request could hold the token.
  await restart([`PLAN:step alex 10m`, "TELEGRAM_URL:http://127.0.0.1:9"]);
  await call("POST", "unreachable");
  await until("the log", () => /"alert_id":"unreachable",.*"sendMessage got no answer"/.exec(output()) ?? undefined);
  const hidden = [
    bot.token,
    bot.secret,
    owner,
    ...codes,
    String(alex),
    String(sam),
    String(stranger),
    String(kim),
    "*disk*",
  ];
  for (const secret of hidden) assert.ok(!output().includes(secret), "a private value is in the output");
  // Wrangler itself prints the plan when it starts, so for the names only Bellrope's own lines count.
  const own = output()
    .split("\n")
    .filter((line) => line.includes('"version":'));
  assert.ok(own.length > 0);
  for (const line of own) assert.doesNotMatch(line, /ghost|alex|sam/);
});
