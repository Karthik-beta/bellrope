// Sends made-up alerts to a deployed test Worker, and compares what they cost with the free plan (KEEP-5, F-19).
// Usage: measure.mjs FILE [--alerts 1000] [--gap-ms 1000] [--wait-minutes 80] [--steps 3] [--share 0.5] [--secrets-file FILE]
// FILE keeps what was sent. Run it again with the same FILE to repeat only the report.
// --send-only stops before the report, and needs no Cloudflare token. measure.yml sends that way in CI.
// ALERT_URL, SENDERS, CLOUDFLARE_API_TOKEN and CLOUDFLARE_ACCOUNT_ID come from the environment or the secrets file.
import { readFileSync, writeFileSync } from "node:fs";
import { setTimeout as sleep } from "node:timers/promises";
import { parseArgs } from "node:util";
import { isMain, report } from "./lib.mjs";

const MINUTE_MS = 60_000;
const CPU_LIMIT_MS = 10;
/** The free plan's limits for one day: requests to Workers, requests to objects, and stored rows written. */
const DAY = 100_000;
/** Counted by hand in the adapter's code. The first run wrote 33 rows for each alert, and this says 45. That is on the
 * safe side: it can only refuse a run too early. It assumes that no message is taken, so the last is tried for an hour. */
const ROWS = { start: 1, step: 9, resolve: 4, lastMessage: 30 };
/** How many alerts one sender may start at once, from STARTS_A_DAY in senders.rs. A plan with more than 13 steps
 * allows fewer. */
const STARTS_AT_ONCE = 25;
/** A sender that has to wait longer than this for one request stops. */
const LONGEST_WAIT_MS = 15 * MINUTE_MS;
/** Cloudflare's numbers arrive minutes late, and storage is counted in periods of about five minutes. */
const LATE_MS = 10 * MINUTE_MS;

/** @typedef {{ key: string, accepted: boolean, expected: string, ended: string, opened: number }} Alert */
/** @typedef {{ script: string, from: string, to: string, requests: number, refused: number, failed: number, alerts: Alert[] }} Sent */
/** @typedef {{ status: string, round: number, history: ({ what: string } | null)[] }} State */
/** @typedef {{ status: number, retryAfter: string | null, state?: State | undefined }} Reply */
/** @typedef {(method: string, path: string, text?: string) => Promise<Reply>} Call */
/** @typedef {{ requests: number, errors: number, sampled: boolean, p50Ms: number, p99Ms: number, highestMs: number, objectRequests: number, objectErrors: number, objectCpuMs: number, rowsRead: number, rowsWritten: number }} Used */
/** @typedef {{ dimensions: { namespaceId: string }, sum: { requests: number, errors: number } }} ObjectGroup */
/** @typedef {{ dimensions: { namespaceId: string }, sum: { cpuTime: number, rowsRead: number, rowsWritten: number } }} StorageGroup */
/** @typedef {{ avg: { sampleInterval: number }, max: { cpuTime: number }, quantiles: { cpuTimeP50: number, cpuTimeP99: number }, sum: { requests: number, errors: number } }} WorkerGroup */
/** @typedef {{ worker: WorkerGroup[], objects: ObjectGroup[], storage: StorageGroup[] }} Account */

/** What a run will use. Half of the alerts are resolved, and the others run out.
 * @param {number} alerts
 * @param {number} steps how many steps an alert goes through before it runs out, with every repeat */
export function estimate(alerts, steps) {
  const resolved = Math.ceil(alerts / 2);
  const ranOut = alerts - resolved;
  return {
    "requests to the Worker": 2 * alerts + resolved,
    // Each start asks for the sender's count, and each run for the people. Each step wakes the object and tells the
    // list. The last message does all but the first every five minutes for an hour.
    "requests to objects": resolved * (7 + 2 * steps) + ranOut * (41 + 2 * steps),
    "stored rows written":
      alerts * ROWS.start +
      resolved * (ROWS.step * steps + ROWS.resolve) +
      ranOut * (ROWS.step * steps + ROWS.lastMessage),
  };
}

/** @param {Record<string, number>} use @param {number} share */
export const tooMuch = (use, share) =>
  Object.entries(use)
    .filter(([, count]) => count > DAY * share)
    .map(([what, count]) => `${count} ${what} is more than ${share * 100}% of the free plan's ${DAY} a day`);

/** @param {number} alerts @param {number} senders */
export function tooFew(alerts, senders) {
  const needed = Math.ceil(alerts / STARTS_AT_ONCE);
  if (senders >= needed) return [];
  return [`${alerts} alerts need ${needed} senders whose names start with measure-, and SENDERS has ${senders}`];
}

/** How long a refusal asks to wait: seconds or a date, and a minute if it doesn't say.
 * @param {string | null} retryAfter @param {number} nowMs */
export function retryMs(retryAfter, nowMs) {
  if (!retryAfter) return MINUTE_MS;
  const ms = /^\d+$/.test(retryAfter) ? Number(retryAfter) * 1000 : Date.parse(retryAfter) - nowMs;
  return Number.isNaN(ms) ? MINUTE_MS : Math.max(ms, 1000);
}

/**
 * Sends every alert, resolves every second one at once, waits, and reads each once.
 * @param {{ script: string, alerts: number, gapMs: number, waitMs: number }} options
 * @param {Call} call
 * @param {(ms: number) => Promise<unknown>} pause
 * @returns {Promise<Sent>}
 */
export async function send({ script, alerts, gapMs, waitMs }, call, pause) {
  const run = Date.now().toString(36);
  /** @type {Sent} */
  const sent = { script, from: new Date().toISOString(), to: "", requests: 0, refused: 0, failed: 0, alerts: [] };
  let failures = 0;
  /** @type {(...request: Parameters<Call>) => Promise<State | undefined>} */
  const ask = async (...request) => {
    for (let waited = 0; ;) {
      await pause(gapMs);
      sent.requests += 1;
      const { status, retryAfter, state } = await call(...request);
      if (status !== 429) {
        const good = status >= 200 && status < 300;
        failures = good ? 0 : failures + 1;
        if (!good) sent.failed += 1;
        if (failures === 5) throw new Error(`Stopped: five requests in a row failed, the last with status ${status}`);
        return good ? state : undefined;
      }
      sent.refused += 1;
      const ms = retryMs(retryAfter, Date.now());
      waited += ms;
      if (waited > LONGEST_WAIT_MS) throw new Error("Stopped: the Worker asks to wait for more than 15 minutes");
      await pause(ms);
    }
  };
  for (let index = 0; index < alerts; index += 1) {
    const key = `measure-${run}-${index}`;
    const state = await ask("POST", key, `Made-up alert ${index}, sent to measure the cost`);
    const accepted = state?.status === "open";
    const expected = index % 2 === 0 ? "resolved" : "unanswered";
    if (expected === "resolved") await ask("POST", `${key}/resolve`);
    sent.alerts.push({ key, accepted, expected, ended: "", opened: 0 });
  }
  await pause(waitMs);
  for (const alert of sent.alerts) {
    const state = await ask("GET", alert.key);
    alert.ended = state?.status ?? "unreadable";
    alert.opened = state?.history.filter((line) => line?.what === "opened").length ?? 0;
  }
  sent.to = new Date().toISOString();
  return sent;
}

/** @param {Alert[]} alerts */
export const alertProblems = (alerts) =>
  alerts.flatMap(({ key, accepted, expected, ended, opened }) => [
    ...(accepted ? [] : [`${key} wasn't accepted`]),
    ...(opened === 1 ? [] : [`${key} was opened ${opened} times`]),
    ...(ended === expected ? [] : [`${key} is ${ended}, and should be ${expected}`]),
  ]);

/** @template T @param {T[]} groups @param {(group: T) => number} value */
const total = (groups, value) => groups.reduce((sum, group) => sum + value(group), 0);

/** Storage is counted for each kind of object, without the Worker's name, so the requests say which kinds are its own.
 * @param {Account} account
 * @returns {Used} */
export function usage({ worker: [worker], objects, storage }) {
  const own = new Set(objects.map(({ dimensions }) => dimensions.namespaceId));
  const kept = storage.filter(({ dimensions }) => own.has(dimensions.namespaceId));
  return {
    requests: worker?.sum.requests ?? 0,
    errors: worker?.sum.errors ?? 0,
    sampled: (worker?.avg.sampleInterval ?? 1) > 1,
    p50Ms: (worker?.quantiles.cpuTimeP50 ?? 0) / 1000,
    p99Ms: (worker?.quantiles.cpuTimeP99 ?? 0) / 1000,
    highestMs: (worker?.max.cpuTime ?? 0) / 1000,
    objectRequests: total(objects, ({ sum }) => sum.requests),
    objectErrors: total(objects, ({ sum }) => sum.errors),
    objectCpuMs: total(kept, ({ sum }) => sum.cpuTime) / 1000,
    rowsRead: total(kept, ({ sum }) => sum.rowsRead),
    rowsWritten: total(kept, ({ sum }) => sum.rowsWritten),
  };
}

/** Whether Cloudflare has counted everything. A sampled count is an estimate, so it may be a little lower.
 * @param {Sent} sent @param {Used} use */
export const complete = ({ requests }, use) =>
  use.requests >= requests * (use.sampled ? 0.9 : 1) && use.rowsWritten > 0 && use.objectRequests > 0;

/** @param {Sent} sent @param {Used} use @returns {{ facts: string[], problems: string[] }} */
export function verdict(sent, use) {
  const { alerts } = sent;
  const wrong = alertProblems(alerts);
  const each = (/** @type {number} */ count) => (count / alerts.length).toFixed(1);
  const ended = (/** @type {string} */ status) => alerts.filter((alert) => alert.ended === status).length;
  return {
    facts: [
      `Alerts: ${alerts.length} sent, ${ended("resolved")} resolved, ${ended("unanswered")} unanswered`,
      `Requests: ${sent.requests} sent, ${sent.refused} refused with 429, ${sent.failed} failed. Cloudflare counted ${use.requests}, with the check each minute`,
      `CPU time of the Worker: ${use.p50Ms} ms at the 50th percentile, ${use.p99Ms} ms at the 99th, ${use.highestMs} ms at most. The limit is ${CPU_LIMIT_MS} ms`,
      `CPU time of the objects: ${(use.objectCpuMs / (use.objectRequests || 1)).toFixed(2)} ms on average for ${use.objectRequests} requests. Cloudflare gives no percentiles for them`,
      `Errors that Cloudflare counted: ${use.errors} in the Worker, ${use.objectErrors} in the objects`,
      `Stored rows for each alert: ${each(use.rowsWritten)} written, ${each(use.rowsRead)} read. That allows ${Math.floor((DAY * alerts.length) / (use.rowsWritten || Infinity))} such alerts a day`,
      use.sampled ? "Cloudflare sampled the requests, so these are estimates" : "Cloudflare didn't sample the requests",
    ],
    problems: [
      ...wrong.slice(0, 10),
      ...(wrong.length > 10 ? [`and ${wrong.length - 10} more`] : []),
      ...(sent.failed > 0 ? [`${sent.failed} requests failed`] : []),
      ...(use.errors + use.objectErrors > 0 ? [`Cloudflare counted ${use.errors + use.objectErrors} errors`] : []),
      ...(use.p99Ms < CPU_LIMIT_MS ? [] : [`99 of 100 requests don't stay under ${CPU_LIMIT_MS} ms (KEEP-5)`]),
      ...(complete(sent, use)
        ? []
        : ["Cloudflare hasn't counted everything yet. Run this again later with the same file"]),
    ],
  };
}

// Percentiles can't be added up, so the Worker's come as one group. Times are in microseconds.
const QUERY = `query ($account: string!, $script: string!, $from: Time!, $to: Time!) {
  viewer { accounts(filter: { accountTag: $account }) {
    worker: workersInvocationsAdaptive(limit: 1, filter: { scriptName: $script, datetime_geq: $from, datetime_leq: $to }) {
      avg { sampleInterval } max { cpuTime } quantiles { cpuTimeP50 cpuTimeP99 } sum { requests errors }
    }
    objects: durableObjectsInvocationsAdaptiveGroups(limit: 1000, filter: { scriptName: $script, datetime_geq: $from, datetime_leq: $to }) {
      dimensions { namespaceId } sum { requests errors }
    }
    storage: durableObjectsPeriodicGroups(limit: 1000, filter: { datetime_geq: $from, datetime_leq: $to }) {
      dimensions { namespaceId } sum { cpuTime rowsRead rowsWritten }
    }
  } }
}`;

/** @param {Sent} sent @param {string} account @param {string} token @returns {Promise<Used>} */
async function fetchUsed({ script, from, to }, account, token) {
  const until = new Date(Date.parse(to) + LATE_MS).toISOString();
  const reply = await fetch("https://api.cloudflare.com/client/v4/graphql", {
    method: "POST",
    headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
    body: JSON.stringify({ query: QUERY, variables: { account, script, from, to: until } }),
    signal: AbortSignal.timeout(30_000),
  });
  const { data, errors } =
    /** @type {{ data?: { viewer: { accounts: Account[] } } | null, errors?: { message: string }[] | null }} */ (
      await reply.json()
    );
  const [found] = data?.viewer.accounts ?? [];
  if (errors?.length || !found) {
    const why = errors?.map(({ message }) => message).join("; ") ?? "no account";
    throw new Error(`Cloudflare's analytics answered ${reply.status}: ${why}`);
  }
  return usage(found);
}

/** The senders take turns to start alerts, so that none reaches its limit.
 * @param {string} address @param {string[]} secrets @returns {Call} */
export const caller = (address, secrets) => async (method, path, text) => {
  const [secret = ""] = secrets;
  if (text) secrets = [...secrets.slice(1), secret];
  try {
    const reply = await fetch(new URL(`/pager/${path}`, address), {
      method,
      headers: { authorization: `Bearer ${secret}` },
      ...(text ? { body: text } : {}),
      signal: AbortSignal.timeout(30_000),
    });
    const body = await reply.text();
    const state = reply.ok ? /** @type {State} */ (JSON.parse(body)) : undefined;
    return { status: reply.status, retryAfter: reply.headers.get("retry-after"), state };
  } catch {
    return { status: 0, retryAfter: null }; // no answer, or one that can't be read
  }
};

const REPORT_NAMES = ["CLOUDFLARE_API_TOKEN", "CLOUDFLARE_ACCOUNT_ID"];

/** One secret for each sender that is only for measuring, so that a real sender's limit is never used up.
 * @param {unknown} list the lines of SENDERS, each with a name and a secret */
function measuringSecrets(list) {
  const lines = typeof list === "string" ? list.split("\n").map((line) => line.trim().split(/\s+/)) : [];
  const found = new Map(lines.map(([name = "", secret = ""]) => [name, secret]));
  return [...found].filter(([name, secret]) => name.startsWith("measure-") && secret).map(([, secret]) => secret);
}

/** Reads the four settings. A message names a setting, and never repeats its value.
 * @param {Record<string, string | undefined>} environment
 * @param {string} [file] the text of the secrets file
 * @param {boolean} [sendOnly] without the token and the account, which only the report needs */
export function readSettings(environment, file = "{}", sendOnly = false) {
  /** @type {Record<string, unknown>} */
  let saved;
  try {
    saved = /** @type {Record<string, unknown>} */ (JSON.parse(file));
  } catch {
    throw new Error("The secrets file isn't JSON"); // the original message would quote it
  }
  const [address, token, account] = ["ALERT_URL", ...(sendOnly ? [] : REPORT_NAMES)].map((name) => {
    const value = environment[name] ?? saved[name];
    if (typeof value !== "string" || !/^[\x21-\x7e]+$/.test(value)) throw new Error(`${name} is missing or unusable`);
    return value;
  });
  const { protocol, hostname } = new URL(address ?? "");
  if (protocol !== "https:" && hostname !== "127.0.0.1") throw new Error("ALERT_URL must start with https://");
  // The first part of a workers.dev address is the Worker's name.
  return {
    address: address ?? "",
    secrets: measuringSecrets(environment.SENDERS ?? saved.SENDERS),
    token: token ?? "",
    account: account ?? "",
    script: hostname.split(".")[0] ?? "",
  };
}

/** What an earlier run sent. Only a missing file means that there was none, so a damaged one never starts another run.
 * @param {string} file @returns {Sent | undefined} */
export function earlier(file) {
  try {
    return /** @type {Sent} */ (JSON.parse(readFileSync(file, "utf8")));
  } catch (error) {
    if (error instanceof Error && "code" in error && error.code === "ENOENT") return undefined;
    throw error;
  }
}

if (isMain(import.meta.url)) {
  const text = /** @type {const} */ ({ type: "string" });
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      alerts: { ...text, default: "1000" },
      "gap-ms": { ...text, default: "1000" },
      "wait-minutes": { ...text, default: "80" },
      steps: { ...text, default: "3" },
      share: { ...text, default: "0.5" },
      "secrets-file": text,
      "send-only": { type: "boolean", default: false },
    },
  });
  const [file] = positionals;
  if (!file) throw new Error("Usage: measure.mjs FILE [options]. FILE keeps what was sent");
  const [alerts = 0, gapMs = 0, wait = 0, steps = 0, share = 0] = [
    values.alerts,
    values["gap-ms"],
    values["wait-minutes"],
    values.steps,
    values.share,
  ].map(Number);
  if (
    ![alerts, gapMs, steps].every((value) => Number.isInteger(value) && value > 0) ||
    !(wait >= 0) ||
    !(share > 0 && share <= 1)
  )
    throw new Error("The numbers must be above zero, and the share at most 1");
  const settings = values["secrets-file"];
  const { address, secrets, token, account, script } = readSettings(
    process.env,
    settings ? readFileSync(settings, "utf8") : undefined,
    values["send-only"],
  );

  let sent = earlier(file);
  if (!sent) {
    const use = estimate(alerts, steps);
    for (const [what, count] of Object.entries(use))
      console.log(`About ${count} ${what}: ${((count / DAY) * 100).toFixed(1)}% of the free plan's ${DAY} a day`);
    const minutes = (use["requests to the Worker"] * gapMs) / MINUTE_MS + wait;
    console.log(`Sending ${alerts} alerts to ${script} takes at least ${Math.ceil(minutes)} minutes`);
    const problems = [...tooMuch(use, share), ...tooFew(alerts, secrets.length)];
    if (problems.length > 0) {
      report([...problems, "Nothing was sent. Lower --alerts, add senders, or raise --share"]);
      process.exit();
    }
    sent = await send({ script, alerts, gapMs, waitMs: wait * MINUTE_MS }, caller(address, secrets), sleep);
    writeFileSync(file, JSON.stringify(sent));
  }
  if (values["send-only"]) process.exit();

  await sleep(Math.max(0, Date.parse(sent.to) + LATE_MS - Date.now()));
  let use = await fetchUsed(sent, account, token);
  // Two equal answers five minutes apart, or an hour.
  for (let looks = 0, before = -1; looks < 12 && !(complete(sent, use) && use.rowsWritten === before); looks += 1) {
    console.log("Waiting five minutes for Cloudflare's numbers");
    before = use.rowsWritten;
    await sleep(5 * MINUTE_MS);
    use = await fetchUsed(sent, account, token);
  }
  const { facts, problems } = verdict(sent, use);
  for (const fact of facts) console.log(fact);
  report(problems);
}
