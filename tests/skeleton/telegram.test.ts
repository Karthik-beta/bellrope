// The pretend Telegram behaves like the Bot API's documentation, read on 27 December 2026.
import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { after, test } from "node:test";
import { type Message, pretendTelegram } from "./telegram.ts";

const telegram = await pretendTelegram("1:made-up");
const received: { secret: unknown; body: unknown }[] = [];
const webhook = createServer((request, response) => {
  let body = "";
  request.on("data", (part: Buffer) => (body += part.toString()));
  request.on("end", () => {
    const update = JSON.parse(body) as { callback_query?: { id: string } };
    received.push({ secret: request.headers["x-telegram-bot-api-secret-token"], body: update });
    const id = update.callback_query?.id;
    const reply = id ? call("answerCallbackQuery", { callback_query_id: id, text: "seen" }) : Promise.resolve();
    void reply.then(() => response.end());
  });
});
await once(webhook.listen(0, "127.0.0.1"), "listening");
after(() => {
  telegram.close();
  webhook.close();
});

async function call(method: string, body: object, token = "1:made-up"): Promise<[number, unknown]> {
  const signal = AbortSignal.timeout(500);
  const reply = await fetch(`${telegram.url}/bot${token}/${method}`, {
    method: "POST",
    body: JSON.stringify(body),
    signal,
  });
  return [reply.status, await reply.json()];
}

const buttons = (data: string) => ({ inline_keyboard: [[{ text: "Resolve", callback_data: data }]] });
const last = (): Message => {
  const message = telegram.messages.at(-1);
  assert.ok(message);
  return message;
};

test("a message is kept, and an edit changes it and its buttons", async () => {
  const [status, reply] = await call("sendMessage", { chat_id: 5, text: "one", reply_markup: buttons("a") });
  assert.equal(status, 200);
  const { message_id } = last();
  const chat = { id: 5, type: "private" };
  assert.deepEqual(reply, { ok: true, result: { message_id, date: 1, chat, text: "one" } });
  assert.equal((await call("editMessageText", { chat_id: 5, message_id, text: "two" }))[0], 200);
  assert.deepEqual(last(), { message_id, chat_id: 5, text: "two" });
  assert.equal((await call("editMessageText", { chat_id: 6, message_id, text: "two" }))[0], 400);
});

test("a wrong token and a message that breaks a limit are refused", async () => {
  assert.equal((await call("sendMessage", { chat_id: 5, text: "one" }, "wrong"))[0], 401);
  assert.equal((await call("unknown", {}))[0], 404);
  for (const body of [{ text: "" }, { text: "a".repeat(4097) }, { text: "a", reply_markup: buttons("a".repeat(65)) }])
    assert.equal((await call("sendMessage", { chat_id: 5, ...body }))[0], 400);
});

test("a chat can refuse, and can stay silent", async () => {
  telegram.refusing.add(7);
  const parameters = { retry_after: 5 };
  const refused = { ok: false, error_code: 429, description: "Too Many Requests: retry after 5", parameters };
  assert.deepEqual(await call("sendMessage", { chat_id: 7, text: "one" }), [429, refused]);
  telegram.silent.add(8);
  await assert.rejects(call("sendMessage", { chat_id: 8, text: "one" }), { name: "TimeoutError" });
});

test("a press and a text reach the webhook with its secret", async () => {
  const { port } = webhook.address() as AddressInfo;
  await call("setWebhook", { url: `http://127.0.0.1:${String(port)}/telegram`, secret_token: "agreed" });
  await call("sendMessage", { chat_id: 5, text: "one", reply_markup: buttons("data") });
  assert.deepEqual(await telegram.press(last(), "Resolve", 9), [200, "seen"]);
  assert.equal(await telegram.write(5, "/start CODE"), 200);
  assert.ok(received.every(({ secret }) => secret === "agreed"));
  const [pressed, written] = received.map(({ body }) => JSON.stringify(body));
  assert.match(pressed ?? "", /"from":{"id":9,.*"data":"data"/);
  assert.match(written ?? "", /"chat":{"id":5,"type":"private"},"text":"\/start CODE"/);
  assert.equal((await call("answerCallbackQuery", { callback_query_id: "unknown" }))[0], 400);
});
