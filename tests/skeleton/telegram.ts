// A pretend Telegram: answers like the Bot API, keeps the messages, and lets a test press a button or write to the bot.
import { once } from "node:events";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";

type Button = { text: string; callback_data: string };
type Keyboard = { inline_keyboard: Button[][] };
/** A message as it looks now, after every edit. */
export type Message = { message_id: number; chat_id: number; text: string; reply_markup?: Keyboard };
type Call = Message & { callback_query_id: string; url: string; secret_token?: string };
type Reply = [status: number, body: object];

const okay = (result: unknown): Reply => [200, { ok: true, result }];
const no = (error_code: number, description: string, parameters?: object): Reply => [
  error_code,
  { ok: false, error_code, description, ...(parameters && { parameters }) },
];

/** What Telegram would refuse in a message, or nothing. */
function wrong({ text, reply_markup }: Call): string | undefined {
  if (typeof text !== "string" || text.trim() === "") return "message text is empty";
  if (text.length > 4096) return "message is too long";
  const sizes = (reply_markup?.inline_keyboard ?? []).flat().map((button) => Buffer.byteLength(button.callback_data));
  return sizes.some((size) => size < 1 || size > 64) ? "BUTTON_DATA_INVALID" : undefined;
}

export type PretendTelegram = Awaited<ReturnType<typeof pretendTelegram>>;

/** Starts it with a made-up token. The Bot API is then at `${url}/bot${token}/METHOD`. */
export async function pretendTelegram(token: string) {
  const messages: Message[] = [];
  /** The replies to presses: the query and the text that the person saw. */
  const replies = new Map<string, string>();
  /** Chats whose messages are refused, as when a person has blocked the bot. */
  const refusing = new Set<number>();
  /** Chats whose messages never get an answer. */
  const silent = new Set<number>();
  /** The texts that they were sent. */
  const ignored: string[] = [];
  const queries = new Set<string>();
  let webhook = { url: "", secret: "" };
  let updates = 0;

  function answer(method: string, call: Call): Reply {
    const { chat_id, message_id, text, reply_markup } = call;
    const shown = (message: Message): Reply =>
      okay({ message_id: message.message_id, date: 1, chat: { id: chat_id, type: "private" }, text });
    switch (method) {
      case "sendMessage": {
        if (refusing.has(chat_id)) return no(429, "Too Many Requests: retry after 5", { retry_after: 5 });
        const problem = wrong(call);
        if (problem) return no(400, `Bad Request: ${problem}`);
        const message = { message_id: messages.length + 1, chat_id, text, ...(reply_markup && { reply_markup }) };
        messages.push(message);
        return shown(message);
      }
      case "editMessageText": {
        const message = messages.find((sent) => sent.chat_id === chat_id && sent.message_id === message_id);
        if (!message) return no(400, "Bad Request: message to edit not found");
        const problem = wrong(call);
        if (problem) return no(400, `Bad Request: ${problem}`);
        message.text = text;
        // As in the real one, an edit without buttons removes them.
        if (reply_markup) message.reply_markup = reply_markup;
        else delete message.reply_markup;
        return shown(message);
      }
      case "answerCallbackQuery":
        if (!queries.delete(call.callback_query_id)) return no(400, "Bad Request: query ID is invalid");
        replies.set(call.callback_query_id, text);
        return okay(true);
      case "setWebhook":
        webhook = { url: call.url, secret: call.secret_token ?? "" };
        return okay(true);
      default:
        return no(404, "Not Found");
    }
  }

  const server = createServer((request, response) => {
    let body = "";
    request.on("data", (part: Buffer) => (body += part.toString()));
    request.on("end", () => {
      const [, bot, method = ""] = (request.url ?? "").split("/");
      let reply = no(401, "Unauthorized");
      if (bot === `bot${token}`) {
        try {
          const call = JSON.parse(body) as Call;
          if (silent.has(call.chat_id)) {
            ignored.push(call.text);
            return;
          }
          reply = answer(method, call);
        } catch {
          reply = no(400, "Bad Request: can't parse JSON");
        }
      }
      response.writeHead(reply[0], { "content-type": "application/json" }).end(JSON.stringify(reply[1]));
    });
  });
  await once(server.listen(0, "127.0.0.1"), "listening");

  /** Sends an update to the webhook, and returns the status that it answered. */
  async function update(content: object): Promise<number> {
    updates += 1;
    const reply = await fetch(webhook.url, {
      method: "POST",
      headers: { "content-type": "application/json", "x-telegram-bot-api-secret-token": webhook.secret },
      body: JSON.stringify({ update_id: updates, ...content }),
    });
    await reply.arrayBuffer();
    return reply.status;
  }

  return {
    url: `http://127.0.0.1:${String((server.address() as AddressInfo).port)}`,
    messages,
    refusing,
    silent,
    ignored,
    /** Presses a button of a message, also of an older copy of it. Returns the status, and what the person saw. */
    async press(message: Message, label: string, person = message.chat_id): Promise<[number, string | undefined]> {
      const button = message.reply_markup?.inline_keyboard.flat().find(({ text }) => text === label);
      if (!button) throw new Error(`the message has no button ${label}`);
      const id = `query-${String(updates)}`;
      queries.add(id);
      const from = { id: person, is_bot: false, first_name: "Made up" };
      const chat = { id: message.chat_id, type: "private" };
      const shown = { message_id: message.message_id, date: 1, chat, text: message.text };
      const status = await update({
        callback_query: { id, from, message: shown, chat_instance: "1", data: button.callback_data },
      });
      return [status, replies.get(id)];
    },
    /** Writes to the bot in a private chat. */
    write: (person: number, text: string): Promise<number> =>
      update({ message: { message_id: 1, date: 1, chat: { id: person, type: "private" }, text } }),
    close(): void {
      server.closeAllConnections();
      server.close();
    },
  };
}
