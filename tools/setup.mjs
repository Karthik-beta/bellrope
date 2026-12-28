// What an installation needs besides the deployment (KEEP-6). FILE holds the secrets, outside every repository.
// Usage: setup.mjs secrets FILE [--replace-token] | sender FILE NAME | telegram FILE URL [--fixed-ip]
//        | invite FILE URL NAME | people FILE URL | remove FILE URL NAME | heartbeat FILE [--off]
// A secret is never printed, and no message repeats Telegram's address, because the bot's token is part of it.
import { randomBytes } from "node:crypto";
import { lookup } from "node:dns/promises";
import { existsSync, readFileSync, realpathSync, renameSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { Writable } from "node:stream";
import { parseArgs } from "node:util";
import { isMain, report, root } from "./lib.mjs";

const TELEGRAM = "https://api.telegram.org";
const TIMEOUT_MS = 30_000;
const UPDATES = ["message", "callback_query"];
const TOKEN = /^\d+:[\w-]+$/;

/** @typedef {{ url?: string, ip_address?: string, allowed_updates?: string[], pending_update_count?: number, last_error_date?: number, last_error_message?: string }} Webhook */

const newSecret = () => randomBytes(32).toString("hex");

/** The real path of the secrets file. In a repository, one careless commit would publish it.
 * @param {string} file */
function outside(file) {
  const path = existsSync(file)
    ? realpathSync.native(file)
    : join(realpathSync.native(dirname(resolve(file))), basename(file));
  const own = realpathSync.native(root);
  for (let folder = dirname(path), last = path; folder !== last; last = folder, folder = dirname(folder))
    if (folder === own || existsSync(join(folder, ".git")))
      throw new Error(`${file} is inside a repository. Choose a place outside, such as your home folder`);
  return path;
}

/** @param {string} token */
function checked(token) {
  if (!TOKEN.test(token))
    throw new Error("That isn't a bot token. BotFather gives one with digits, a colon and letters");
  return token;
}

/** @param {string} file @returns {Record<string, unknown>} */
function load(file) {
  const text = readFileSync(outside(file), "utf8");
  try {
    return /** @type {Record<string, unknown>} */ (JSON.parse(text));
  } catch {
    throw new Error(`${file} isn't JSON`); // the original message would quote it
  }
}

/** Replaces the file in one step, so that a stop can't lose the secrets.
 * @param {string} file @param {Record<string, unknown>} secrets */
function save(file, secrets) {
  const path = outside(file);
  writeFileSync(`${path}.new`, JSON.stringify(secrets, null, 2), { mode: 0o600 });
  renameSync(`${path}.new`, path);
}

/** @param {string} file @param {string} name @param {RegExp} pattern */
function secret(file, name, pattern) {
  const value = load(file)[name];
  if (typeof value !== "string" || !pattern.test(value)) throw new Error(`${name} in ${file} is missing or unusable`);
  return value;
}

/** @param {string} file @param {string} token */
export function createSecrets(file, token) {
  const secrets = {
    SENDERS: `agent ${newSecret()}`,
    OWNER_SECRET: newSecret(),
    TELEGRAM_TOKEN: checked(token),
    TELEGRAM_SECRET: newSecret(),
  };
  try {
    writeFileSync(outside(file), JSON.stringify(secrets, null, 2), { mode: 0o600, flag: "wx" });
  } catch (error) {
    if (error instanceof Error && "code" in error && error.code === "EEXIST")
      throw new Error(`${file} already exists, and nothing was changed`, { cause: error });
    throw error;
  }
}

/** @param {string} file @param {string} token */
export const replaceToken = (file, token) => save(file, { ...load(file), TELEGRAM_TOKEN: checked(token) });

/** Adds a sender, or another secret for one that is there, so that the old and the new one work side by side.
 * @param {string} file @param {string} name @returns {string} what happened */
export function addSender(file, name) {
  if (!/^[A-Za-z0-9-]{1,64}$/.test(name)) throw new Error("A sender's name is 1 to 64 letters, digits or hyphens");
  const secrets = load(file);
  const list = typeof secrets.SENDERS === "string" ? secrets.SENDERS.split("\n").filter((line) => line.trim()) : [];
  save(file, { ...secrets, SENDERS: [...list, `${name} ${newSecret()}`].join("\n") });
  const count = list.filter((line) => line.trim().split(/\s+/)[0] === name).length + 1;
  return count === 1 ? `Added ${name}` : `${name} now has ${count} secrets, and each works until its line is removed`;
}

/** Sets the address that is called each minute (KEEP-7), or "off". A deployment keeps a secret that the file leaves out.
 * @param {string} file @param {string} address */
export function setHeartbeat(file, address) {
  if (address !== "off" && !(URL.canParse(address) && new URL(address).protocol === "https:"))
    throw new Error("The heartbeat's address must start with https://");
  save(file, { ...load(file), HEARTBEAT_URL: address });
}

/** Asks on the terminal, and shows nothing of the answer.
 * @param {string} question @param {NodeJS.ReadableStream} input @param {NodeJS.WritableStream} output
 * @returns {Promise<string>} */
export async function ask(question, input, output) {
  output.write(question);
  const nowhere = new Writable({ write: (_part, _encoding, done) => done() });
  const terminal = createInterface({ input, output: nowhere, terminal: true });
  try {
    return await new Promise((done, stop) => {
      terminal.once("line", (line) => done(line.trim()));
      terminal.once("close", () => stop(new Error("Stopped. Nothing was saved")));
    });
  } finally {
    terminal.close();
    output.write("\n");
  }
}

/** @param {string} given */
function workerAddress(given) {
  const address = new URL(given);
  if (address.protocol !== "https:" && address.hostname !== "127.0.0.1")
    throw new Error("The Worker's address must start with https://");
  return address;
}

/** @param {string} token @param {string} method @param {object} body @param {string} api @returns {Promise<unknown>} */
async function telegram(token, method, body, api) {
  /** @type {{ ok: boolean, result?: unknown, error_code?: number, description?: string }} */
  let reply;
  try {
    const answer = await fetch(`${api}/bot${token}/${method}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    reply = /** @type {typeof reply} */ (await answer.json());
  } catch {
    // The original error could hold the address, and so the token.
    throw new Error(`Telegram gave no usable answer to ${method}. Check the network, and try again`);
  }
  if (reply.ok) return reply.result;
  const why = String(reply.description).replaceAll(token, "TOKEN");
  const known = reply.error_code === 401 || reply.error_code === 404;
  const hint = known
    ? ". The token is wrong or was replaced. A person can enter the right one: setup:secrets with --replace-token"
    : /resolve host/i.test(why)
      ? ". A new name can take some minutes. Try again, and if it still fails, add --fixed-ip"
      : "";
  throw new Error(`Telegram refused ${method}: ${why}${hint}`);
}

/** @param {string} token @param {string} api */
const botName = async (token, api) =>
  /** @type {{ username: string }} */ (await telegram(token, "getMe", {}, api)).username;

/** Tells Telegram where the Worker is, and reads back what it kept.
 * @param {string} file @param {string} given @param {boolean} fixedIp @param {string} [api]
 * @returns {Promise<{ facts: string[], problems: string[] }>} */
export async function connectTelegram(file, given, fixedIp, api = TELEGRAM) {
  const address = workerAddress(given);
  const url = new URL("/telegram", address).href;
  const token = secret(file, "TELEGRAM_TOKEN", TOKEN);
  const secret_token = secret(file, "TELEGRAM_SECRET", /^[\w-]{32,256}$/);
  const bot = await botName(token, api);
  const ip = fixedIp ? (await lookup(address.hostname, { family: 4 })).address : undefined;
  const wanted = { url, secret_token, allowed_updates: UPDATES, ...(ip && { ip_address: ip }) };
  await telegram(token, "setWebhook", wanted, api);
  const kept = /** @type {Webhook} */ (await telegram(token, "getWebhookInfo", {}, api));
  const failed = kept.last_error_date
    ? [
        `Its last failed delivery was at ${new Date(kept.last_error_date * 1000).toISOString()}: ${kept.last_error_message}`,
      ]
    : [];
  return {
    facts: [
      `@${bot} sends messages and button presses to ${url}`,
      ...(ip ? [`It sends them only to ${ip}. If that address changes, answers stop arriving`] : []),
      `${kept.pending_update_count ?? 0} are waiting`,
      ...failed,
    ],
    problems: [
      ...(kept.url === url ? [] : ["Telegram kept another address. Is something else using this bot?"]),
      ...(UPDATES.every((kind) => kept.allowed_updates?.includes(kind))
        ? []
        : ["Telegram doesn't send every kind of update that is needed"]),
      ...(ip && kept.ip_address !== ip ? ["Telegram didn't keep the fixed IP address"] : []),
    ],
  };
}

/** Asks the Worker something that only the owner may, and returns the answer.
 * @param {string} file @param {URL} address @param {string} path @param {string} body */
async function asOwner(file, address, path, body) {
  const owner = secret(file, "OWNER_SECRET", /^[\x21-\x7e]{32,}$/);
  const reply = await fetch(new URL(path, address), {
    method: "POST",
    headers: { authorization: `Bearer ${owner}` },
    body,
    signal: AbortSignal.timeout(TIMEOUT_MS),
  }).catch(() => {
    throw new Error(`${address.host} gave no answer. Is the address right, and the Worker deployed?`);
  });
  const text = await reply.text();
  if (!reply.ok) throw new Error(`The Worker answered ${reply.status}: ${text.slice(0, 200)}`);
  return text;
}

/** The names of who is connected (TEL-7). @param {string} file @param {string} given @returns {Promise<string[]>} */
export async function people(file, given) {
  const address = workerAddress(given);
  const text = await asOwner(file, address, "/people", "");
  /** @type {unknown} */
  let names;
  try {
    names = JSON.parse(text);
  } catch {
    names = null;
  }
  if (!Array.isArray(names) || !names.every((name) => typeof name === "string" && /^[a-z0-9-]+$/.test(name)))
    throw new Error(`The answer from ${address.host} isn't a list of names. Is the address right?`);
  return /** @type {string[]} */ (names);
}

/** @param {string} file @param {string} given @param {string} name */
export async function removePerson(file, given, name) {
  const address = workerAddress(given);
  if ((await asOwner(file, address, "/remove", name)) !== "removed")
    throw new Error(`The answer from ${address.host} isn't the Worker's. Is the address right?`);
}

/** Makes a code for a person in the plan (TEL-6), and returns the link that they open.
 * @param {string} file @param {string} given @param {string} name @param {string} [api] */
export async function inviteLink(file, given, name, api = TELEGRAM) {
  const address = workerAddress(given);
  const bot = await botName(secret(file, "TELEGRAM_TOKEN", TOKEN), api);
  const text = await asOwner(file, address, "/invite", name);
  if (!/^\w{16}$/.test(text)) throw new Error(`The answer from ${address.host} isn't a code. Is the address right?`);
  return `https://t.me/${bot}?start=${text}`;
}

/** @param {string} what @returns {Promise<string>} */
async function fromPerson(what) {
  if (!process.stdin.isTTY) throw new Error(`A person has to run this in a terminal, because it asks for ${what}`);
  return ask(`Paste ${what} and press Enter. It stays hidden: `, process.stdin, process.stdout);
}

/** @param {string} file @param {boolean} replace */
async function secretsCommand(file, replace) {
  // First, so that nobody types a token for nothing.
  const there = existsSync(outside(file));
  if (there && !replace)
    throw new Error(`${file} already exists, and nothing was changed. --replace-token replaces only the bot's token`);
  if (!there && replace) throw new Error(`${file} doesn't exist`);
  const token = await fromPerson("the bot's token");
  if (replace) replaceToken(file, token);
  else createSecrets(file, token);
  console.log(replace ? `Replaced the token in ${file}` : `Saved ${file}. Its first sender is called agent`);
}

async function main() {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      "replace-token": { type: "boolean", default: false },
      "fixed-ip": { type: "boolean", default: false },
      off: { type: "boolean", default: false },
    },
  });
  const [command, file = "", one = "", two = ""] = positionals;
  const shape = `${command} ${positionals.length - 1}`;
  if (shape === "secrets 1") {
    await secretsCommand(file, values["replace-token"]);
  } else if (shape === "sender 2") {
    console.log(`${addSender(file, one)}. Deploy with this file to use it`);
  } else if (shape === "telegram 2") {
    const { facts, problems } = await connectTelegram(file, one, values["fixed-ip"]);
    for (const fact of facts) console.log(fact);
    report(problems);
  } else if (shape === "invite 3") {
    console.log(`${await inviteLink(file, one, two)}\nIt works once, for 15 minutes. Give it only to ${two}`);
  } else if (shape === "people 2") {
    const names = await people(file, one);
    console.log(names.join("\n") || "Nobody is connected");
  } else if (shape === "remove 3") {
    await removePerson(file, one, two);
    console.log(`Removed ${two}. A new link from invite connects them again`);
  } else if (shape === "heartbeat 1") {
    setHeartbeat(file, values.off ? "off" : await fromPerson("the heartbeat's address"));
    console.log(`The heartbeat is ${values.off ? "off" : "set"} in ${file}. Deploy with this file to use it`);
  } else {
    throw new Error(
      "Usage: secrets FILE | sender FILE NAME | telegram FILE URL | invite FILE URL NAME | people FILE URL | " +
        "remove FILE URL NAME | heartbeat FILE",
    );
  }
}

if (isMain(import.meta.url))
  await main().catch((/** @type {unknown} */ error) =>
    report([error instanceof Error ? error.message : String(error)]),
  );
