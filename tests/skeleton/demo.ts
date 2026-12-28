// Three made-up alerts for someone who has never seen Bellrope: mise run demo. docs/guides/demo.md explains it.
import { setTimeout as sleep } from "node:timers/promises";
import { isMain } from "../../tools/lib.mjs";
import { address, bot, clean, connect, hook, kill, recent, senders, start } from "./runtime.ts";
import { type Message, pretendTelegram } from "./telegram.ts";

type State = { status: string; history: { what: string; step: number; at_ms: number }[] };
/** How a story must end: what Bellrope saved, and what each phone shows. */
type Story = { key: string; text: string; status: string; history: string[]; phones: string[] };

/** The people in the plan, in its order, and their made-up chat numbers. */
const people = [
  { name: "Alex", chat: 101 },
  { name: "Sam", chat: 102 },
] as const;
const [alex, sam] = people;
const PLAN = "step alex 10s\nstep sam 10s";

export const answered: Story = {
  key: "website-down",
  text: "The website of the shop is down",
  status: "acknowledged",
  history: ["opened 0", "taken 0", "acknowledged 0"],
  phones: ["Alex: Alert website-down: acknowledged by alex"],
};
const passedOn: Story = {
  key: "backup-failed",
  text: "Last night's backup failed",
  status: "resolved",
  history: ["opened 0", "taken 0", "timed out 0", "taken 1", "resolved 1"],
  phones: ["Alex: Alert backup-failed: resolved by sam", "Sam: Alert backup-failed: resolved by sam"],
};
const unanswered: Story = {
  key: "disk-full",
  text: "The disk of the database is full",
  status: "unanswered",
  history: ["opened 0", "taken 0", "timed out 0", "taken 1", "timed out 1"],
  phones: [
    "Alex: Alert disk-full",
    "Sam: Alert disk-full",
    "Alex: Nobody answered alert disk-full, and nobody else will be contacted.",
    "Sam: Nobody answered alert disk-full, and nobody else will be contacted.",
  ],
};

const nameOf = (chat: number) => people.find((person) => person.chat === chat)?.name ?? "A stranger";
/** The last line of a message, which says what happened to the alert. */
const note = ({ text }: Message) => text.split("\n").at(-1) ?? "";

/** How the saved alert and the phones differ from the story. Empty when it ended as told. */
export function differences(story: Story, state: State, messages: Message[]): string[] {
  const pairs = [
    ["status", story.status, state.status],
    ["history", story.history.join(", "), state.history.map(({ what, step }) => `${what} ${step}`).join(", ")],
    [
      "phones",
      story.phones.join(" | "),
      messages
        .filter(({ text }) => text.startsWith(story.text))
        .map((message) => `${nameOf(message.chat_id)}: ${note(message)}`)
        .join(" | "),
    ],
  ];
  return pairs
    .filter(([, told, real]) => told !== real)
    .map(([what, told, real]) => `${story.key}, ${what}: expected "${told}", and got "${real}"`);
}

async function call(method: string, { key, text }: Story): Promise<State> {
  const headers = { authorization: `Bearer ${senders[0]?.secret ?? ""}` };
  const reply = await fetch(`${address()}/pager/${key}`, { method, headers, body: method === "POST" ? text : null });
  if (!reply.ok) throw new Error(`${method} ${key} got status ${reply.status}\n${recent()}`);
  return (await reply.json()) as State;
}

/** Runs the stories, and returns every difference between them and what really happened. */
async function demo(): Promise<string[]> {
  const telegram = await pretendTelegram(bot.token);
  const vars = [`PLAN:${PLAN}`, `TELEGRAM_URL:${telegram.url}`];
  let began = 0;
  let shown = 0;
  const say = (at_ms: number, line: string) =>
    console.log(`${String(Math.round((at_ms - began) / 1000)).padStart(5)} s  ${line}`);

  /** Prints each new line of the saved history, until the given one is there. */
  async function until(story: Story, event: string): Promise<void> {
    for (let tries = 0; tries < 160; tries += 1) {
      const { history } = await call("GET", story);
      for (const { what, step, at_ms } of history.slice(shown)) {
        const name = people[step]?.name ?? "";
        const lines: Record<string, string> = {
          taken: `${name} gets a message with two buttons, Acknowledge and Resolve.`,
          "timed out": `${name} hasn't answered within 10 seconds.`,
          acknowledged: "Bellrope saves the answer, and contacts nobody else.",
          resolved: "Bellrope saves that the problem is over, and contacts nobody else.",
        };
        say(at_ms, lines[what] ?? `Something else happened: ${what}`);
      }
      shown = history.length;
      if (history.some(({ what, step }) => `${what} ${step}` === event)) return;
      await sleep(250);
    }
    throw new Error(`"${event}" didn't happen to ${story.key}\n${recent()}`);
  }

  async function open(title: string, story: Story): Promise<void> {
    console.log(`\n${title}\n`);
    const { history } = await call("POST", story);
    began = history[0]?.at_ms ?? 0;
    shown = 1;
    say(began, `A program reports: "${story.text}". Bellrope saves the alert.`);
  }

  async function press({ name, chat }: (typeof people)[number], label: string, story: Story): Promise<void> {
    const message = telegram.messages.findLast(({ chat_id, text }) => chat_id === chat && text.startsWith(story.text));
    if (!message) throw new Error(`${name} has no message about ${story.key}`);
    const [, reply = "nothing"] = await telegram.press(message, label);
    say(Date.now(), `${name} presses ${label}, and reads: "${reply}"`);
  }

  try {
    await start(vars);
    await hook(telegram);
    for (const { name, chat } of people) await connect(telegram, name.toLowerCase(), chat);
    console.log("The plan: contact Alex and wait 10 seconds, then contact Sam and wait 10 seconds.");

    await open("Story 1 of 3: someone answers", answered);
    await until(answered, "taken 0");
    await press(alex, "Acknowledge", answered);
    await until(answered, "acknowledged 0");

    await open("Story 2 of 3: the first person doesn't react", passedOn);
    await until(passedOn, "taken 1");
    await press(sam, "Resolve", passedOn);
    await until(passedOn, "resolved 1");

    await open("Story 3 of 3: nobody answers, and Bellrope itself is killed", unanswered);
    await until(unanswered, "taken 0");
    await kill();
    say(Date.now(), "Bellrope is killed without a warning. Nothing of it runs any more.");
    await start(vars);
    say(Date.now(), "Bellrope is started again, and reads what it had saved.");
    await until(unanswered, "timed out 1");
    const stories = [answered, passedOn, unanswered];
    let found: string[] = [];
    // The phones change a moment after the alert does.
    for (let tries = 0; tries < 40; tries += 1) {
      const compared = stories.map(async (story) => differences(story, await call("GET", story), telegram.messages));
      found = (await Promise.all(compared)).flat();
      if (found.length === 0) break;
      await sleep(250);
    }
    if (found.length === 0) say(Date.now(), 'Alex and Sam both get a last message: "Nobody answered". The alert ends.');

    console.log("\nWhat Bellrope saved in the end:\n");
    for (const story of stories) console.log(`  ${story.key.padEnd(15)}${(await call("GET", story)).status}`);
    return found;
  } finally {
    await clean();
    telegram.close();
  }
}

if (isMain(import.meta.url)) {
  for (const signal of ["SIGINT", "SIGTERM"] as const)
    process.once(signal, () => void clean().finally(() => process.exit(130)));
  console.log(
    "Bellrope demo. The people, the alerts and Telegram are pretend. Bellrope is real, and runs only on this computer.\n" +
      "Building and starting it. The first time takes several minutes.\n",
  );
  const found = await demo();
  for (const line of found) console.error(line);
  console.log(found.length === 0 ? "\nAll three stories ended as told." : "\nFailed: a story ended in another way.");
  process.exitCode = found.length === 0 ? 0 : 1;
}
