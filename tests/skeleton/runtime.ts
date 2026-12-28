// Runs the Worker in Cloudflare's own runtime on this machine.
import { type ChildProcess, spawn, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { folder, wrangler } from "../../tools/worker.mjs";
import type { PretendTelegram } from "./telegram.ts";

/** Every sender's name and secret, as one text for the Worker. The first name has two secrets. */
export const senders = ["steady", "steady", ...Array.from({ length: 20 }, (_, at) => `sender-${at}`)].map((name) => ({
  name,
  secret: randomBytes(24).toString("hex"),
}));
/** The secret of whoever may connect people. */
export const owner = randomBytes(24).toString("hex");
/** What the Worker and the pretend Telegram agreed on. */
export const bot = { token: `1:${randomBytes(24).toString("hex")}`, secret: randomBytes(24).toString("hex") };
const store = mkdtempSync(join(tmpdir(), "bellrope-"));
let log = "";
let url = "";
let runtime: ChildProcess | undefined;

/** Everything that the runtime printed, across restarts. */
export const output = (): string => log;
/** Waits for a line of the log, because the runtime prints it a moment after what it tells. */
export async function printed(line: RegExp): Promise<void> {
  for (let tries = 0; tries < 40 && !line.test(log); tries += 1) await sleep(250);
  if (!line.test(log)) throw new Error(`the log has no ${String(line)}:\n${recent()}`);
}
/** The latest lines without the requests, which would push everything else out of CI's short log. */
export const recent = (): string =>
  log
    .split("\n")
    .filter((line) => line.trim() !== "" && !line.includes("[wrangler:info]") && !line.includes("env."))
    .slice(-12)
    .join("\n");
/** The address, which changes with each start. */
export const address = (): string => url;

async function freePort(): Promise<number> {
  const server = createServer().listen(0, "127.0.0.1");
  await new Promise((done) => server.once("listening", done));
  const bound = server.address();
  await new Promise((done) => server.close(done));
  if (bound === null || typeof bound === "string") throw new Error("no free port");
  return bound.port;
}

const list = () => senders.map((sender) => `${sender.name} ${sender.secret}`).join("\n");

/** Starts the runtime. `vars` replace the ones in `wrangler.json`, and `known` is the list of senders. */
export async function start(vars: string[] = [], known = list()): Promise<void> {
  const already = log.length;
  const port = await freePort();
  url = `http://127.0.0.1:${port}`;
  const secrets = join(store, "secrets.env");
  writeFileSync(
    secrets,
    `SENDERS="${known}"\nOWNER_SECRET=${owner}\nTELEGRAM_TOKEN=${bot.token}\nTELEGRAM_SECRET=${bot.secret}\n`,
  );
  const args = [
    "dev",
    "--ip",
    "127.0.0.1",
    "--port",
    String(port),
    "--persist-to",
    store,
    "--env-file",
    secrets,
    "--test-scheduled",
  ];
  for (const value of vars) args.push("--var", value);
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
      // Its log line comes a moment later. Wait for it, so that nobody counts it as their own request.
      for (let waits = 0; waits < 20 && !/GET \/ 404/.test(log.slice(already)); waits += 1) await sleep(100);
      return;
    } catch {
      await sleep(500);
    }
  }
  throw new Error(`The local runtime did not start:\n${log.slice(-3000)}`);
}

/** Tells the pretend Telegram where to send what people do. Needed after each start, because the address changes. */
export async function hook(telegram: PretendTelegram): Promise<void> {
  const body = JSON.stringify({ url: `${url}/telegram`, secret_token: bot.secret });
  const reply = await fetch(`${telegram.url}/bot${bot.token}/setWebhook`, { method: "POST", body });
  if (!reply.ok) throw new Error("the pretend Telegram refused the webhook");
}

/** Asks something that only the owner may. Returns the status, and the answer or the reason. */
export async function asOwner(path: string, body: string, given = owner): Promise<[number, string]> {
  const headers = { authorization: `Bearer ${given}` };
  const reply = await fetch(`${url}/${path}`, { method: "POST", headers, body });
  return [reply.status, await reply.text()];
}

/** Asks for a code for one person. Returns the status, and the code or the reason. */
export const invite = (name: string, given = owner) => asOwner("invite", name, given);

/** Connects a person with a new code, and returns the code. */
export async function connect(telegram: PretendTelegram, name: string, chat: number): Promise<string> {
  const [, code] = await invite(name);
  const before = telegram.messages.length;
  await telegram.write(chat, `/start ${code}`);
  if (telegram.messages.length === before) throw new Error(`${name} got no test message`);
  return code;
}

/** Stops the runtime at once, without letting it finish anything. */
export async function kill(): Promise<void> {
  const child = runtime;
  if (!child?.pid || child.exitCode !== null || child.signalCode !== null) return;
  const gone = new Promise((done) => child.once("exit", done));
  if (process.platform === "win32") spawnSync("taskkill", ["/T", "/F", "/PID", String(child.pid)]);
  else process.kill(-child.pid, "SIGKILL");
  await gone;
}

/** Stops the runtime and removes what it saved. */
export async function clean(): Promise<void> {
  await kill();
  rmSync(store, { recursive: true, force: true, maxRetries: 5 });
}
