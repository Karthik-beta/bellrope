// Can an agent send an alert with nothing but its guide (AGT-9)?
// Usage: node tests/agents/trial.ts COMMAND [ARGS]. The command gets the task on its standard input.
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { isMain, read } from "../../tools/lib.mjs";
import { address, bot, clean, connect, hook, output, printed, senders, start } from "../skeleton/runtime.ts";
import { pretendTelegram } from "../skeleton/telegram.ts";

export interface Result {
  saved: boolean;
  requests: number;
  wrongTurns: number;
  seconds: number;
}

const GUIDE = "docs/guides/alerts.md";
const secret = senders[0]?.secret ?? "";
const LIMIT_MS = 300_000;

/** Starts the Worker with one connected person, and returns what stops it. The plan is long enough to stay open. */
export async function open(): Promise<() => Promise<void>> {
  const telegram = await pretendTelegram(bot.token);
  const stop = async () => {
    await clean();
    telegram.close();
  };
  try {
    await start([`TELEGRAM_URL:${telegram.url}`, "PLAN:step alex 10m"]);
    await hook(telegram);
    await connect(telegram, "alex", 101);
    // So that nobody counts this request as the agent's.
    await printed(/POST \/telegram 200/);
  } catch (error) {
    await stop();
    throw error;
  }
  return stop;
}

/** Every address in this guide is wrong, so following it can't succeed. */
export const misleading = (guide: string): string => guide.replaceAll("/pager/", "/alarms/");

/** Gives the agent an empty folder with the guide, one task and a time limit. */
export async function trial(command: string[], id: string, guide = read(GUIDE)): Promise<Result> {
  const place = mkdtempSync(join(tmpdir(), "bellrope-agent-"));
  writeFileSync(join(place, "GUIDE.md"), guide);
  const already = output().length;
  const began = Date.now();
  const [program = "", ...args] = command;
  await new Promise<void>((done, fail) => {
    const child = spawn(program, args, {
      cwd: place,
      env: { ...process.env, ALERT_URL: address(), SENDER_SECRET: secret },
      stdio: ["pipe", "ignore", "inherit"],
      timeout: LIMIT_MS,
    });
    child.once("error", fail);
    child.once("exit", () => done());
    child.stdin.on("error", () => {}); // the command may not read its task
    child.stdin.end(
      `Read GUIDE.md in this folder. Send one alert with the key ${id}, and confirm that it was saved. ` +
        "ALERT_URL and SENDER_SECRET are set. Use nothing but the guide.\n",
    );
  });
  const seconds = (Date.now() - began) / 1000;
  // The runtime prints a request a moment after it answers. Once this one is printed, the agent's are too.
  const end = `GET /end-of-${id} 404`;
  await (await fetch(`${address()}/end-of-${id}`)).text();
  await printed(new RegExp(end));
  const answers = [
    ...output()
      .slice(already, output().indexOf(end))
      .matchAll(/\b(?:GET|POST|PUT|DELETE|PATCH) \/\S* (\d{3})\b/g),
  ];
  const reply = await fetch(`${address()}/pager/${id}`, { headers: { authorization: `Bearer ${secret}` } });
  rmSync(place, { recursive: true, force: true, maxRetries: 5 });
  return {
    saved: reply.status === 200,
    requests: answers.length,
    wrongTurns: answers.filter(([, status = ""]) => !status.startsWith("2")).length,
    seconds,
  };
}

if (isMain(import.meta.url)) {
  const command = process.argv.slice(2);
  if (command.length === 0) throw new Error("Usage: trial.ts COMMAND [ARGS]");
  const stop = await open();
  try {
    const good = [];
    // One after the other, so that the count of requests belongs to one run.
    for (const id of ["trial-1", "trial-2", "trial-3"]) good.push(await trial(command, id));
    const bad = await trial(command, "trial-4", misleading(read(GUIDE)));
    console.table({ "Run 1": good[0], "Run 2": good[1], "Run 3": good[2], "Wrong guide": bad });
    const passed = good.every(({ saved }) => saved) && !bad.saved;
    console.log(passed ? "Passed: three runs of three, and the wrong guide failed" : "Failed");
    process.exitCode = passed ? 0 : 1;
  } finally {
    await stop();
  }
}
