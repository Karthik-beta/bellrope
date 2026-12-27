// Asks the language servers that agents use for a definition and its uses (AGT-14).
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { pathToFileURL } from "node:url";

const root = join(import.meta.dirname, "../..");
interface Server {
  command: string;
  args: string[];
  initializationOptions?: object;
}
interface Place {
  uri: string;
}
const servers = JSON.parse(readFileSync(join(root, ".claude/plugins/navigation/.lsp.json"), "utf8")) as Record<
  string,
  Server
>;

/** Starts a server, opens `file`, and asks about the last word of `phrase` until the answer has `enough` places. */
async function places(
  language: string,
  file: string,
  phrase: string,
  method: string,
  enough: number,
): Promise<Place[]> {
  const server = servers[language];
  assert.ok(server);
  const child = spawn(server.command, server.args, { cwd: root, stdio: ["pipe", "pipe", "ignore"] });
  const waiting = new Map<number, (result: unknown) => void>();
  let id = 0;
  let input = Buffer.alloc(0);
  const send = (message: object) => {
    const body = JSON.stringify({ jsonrpc: "2.0", ...message });
    child.stdin.write(`Content-Length: ${Buffer.byteLength(body)}\r\n\r\n${body}`);
  };
  const ask = (name: string, params: object) =>
    new Promise<unknown>((resolve) => {
      waiting.set(++id, resolve);
      send({ id, method: name, params });
    });
  child.stdout.on("data", (chunk: Buffer) => {
    input = Buffer.concat([input, chunk]);
    for (;;) {
      const start = input.indexOf("\r\n\r\n") + 4;
      const length = Number(/Content-Length: (\d+)/i.exec(input.subarray(0, start).toString())?.[1]);
      if (start < 4 || input.length < start + length) return;
      const message = JSON.parse(input.subarray(start, start + length).toString()) as {
        id?: number;
        method?: string;
        result?: unknown;
      };
      input = input.subarray(start + length);
      if (message.id === undefined) continue;
      if (message.method) send({ id: message.id, result: null });
      else waiting.get(message.id)?.(message.result);
    }
  });
  try {
    const uri = pathToFileURL(join(root, file)).href;
    const text = readFileSync(join(root, file), "utf8");
    const at = text.indexOf(phrase);
    assert.ok(at >= 0, `${file} no longer has: ${phrase}`);
    const before = text.slice(0, at + phrase.lastIndexOf(" ") + 1).split("\n");
    await ask("initialize", {
      processId: process.pid,
      rootUri: pathToFileURL(root).href,
      capabilities: {},
      initializationOptions: server.initializationOptions,
    });
    send({ method: "initialized", params: {} });
    send({ method: "textDocument/didOpen", params: { textDocument: { uri, languageId: language, version: 1, text } } });
    const position = { line: before.length - 1, character: before.at(-1)?.length ?? 0 };
    const until = Date.now() + 150_000;
    // The first answers are empty while a server is still reading the project.
    for (;;) {
      const found = await ask(method, {
        textDocument: { uri },
        position,
        context: { includeDeclaration: false },
      });
      const list = (Array.isArray(found) ? found : found ? [found] : []) as Place[];
      if (list.length >= enough || Date.now() > until) return list;
      await sleep(500);
    }
  } finally {
    await Promise.race([ask("shutdown", {}), sleep(5000)]);
    send({ method: "exit" });
    child.stdin.end();
  }
}

const limit = { timeout: 200_000 };

test("Rust: from a call in the Worker to the core, and back to its uses", limit, async () => {
  const [definition] = await places(
    "rust",
    "crates/cloudflare/src/journey.rs",
    "= decide",
    "textDocument/definition",
    1,
  );
  assert.match(definition?.uri ?? "nothing found", /crates\/core\/src\/lib\.rs$/);
  const uses = await places("rust", "crates/core/src/lib.rs", "pub const COUNT_LIMIT", "textDocument/references", 2);
  assert.ok(uses.length >= 2, `${uses.length} uses found`);
});

test("TypeScript: from a call to the definition, and back to its uses", limit, async () => {
  const [definition] = await places(
    "typescript",
    "tests/agents/trial.test.ts",
    "{ clean, start",
    "textDocument/definition",
    1,
  );
  assert.match(definition?.uri ?? "nothing found", /tests\/skeleton\/runtime\.ts$/);
  const uses = await places("typescript", "tests/skeleton/runtime.ts", "function start", "textDocument/references", 2);
  assert.ok(uses.length >= 2, `${uses.length} uses found`);
});
