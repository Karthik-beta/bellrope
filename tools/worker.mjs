// Builds and runs the Worker. Usage: worker.mjs build | deploy | rollback | destroy, then any options for the tool
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { join } from "node:path";
import { isMain, root } from "./lib.mjs";
import { locate } from "./model.mjs";

export const folder = join(root, "crates", "cloudflare");
export const wrangler = join(root, "node_modules", "wrangler", "bin", "wrangler.js");

/** worker-build downloads these tools without checking them, unless it is told where they are. */
function buildEnvironment() {
  const fromWrangler = createRequire(createRequire(join(root, "package.json")).resolve("wrangler"));
  const fromEsbuild = createRequire(fromWrangler.resolve("esbuild"));
  const windows = process.platform === "win32";
  const exe = windows ? ".exe" : "";
  const path = windows ? "esbuild.exe" : "bin/esbuild";
  return {
    ESBUILD_BIN: fromEsbuild.resolve(`@esbuild/${process.platform}-${process.arch}/${path}`),
    WASM_BINDGEN_BIN: locate(`wasm-bindgen${exe}`),
    WASM_OPT_BIN: locate(`wasm-opt${exe}`),
  };
}

/** @type {Record<string, () => [string, string[]]>} */
const COMMANDS = {
  // The faults make one timer fail after saving. Only the local journey sets this.
  build: () => ["worker-build", ["--release", ...(process.env.BELLROPE_FAULTS ? ["--features", "test-faults"] : [])]],
  deploy: () => [process.execPath, [wrangler, "deploy"]],
  rollback: () => [process.execPath, [wrangler, "rollback", "--message", "Rolled back by hand"]],
  destroy: () => [process.execPath, [wrangler, "delete"]],
};

if (isMain(import.meta.url)) {
  const command = COMMANDS[process.argv[2] ?? ""];
  if (!command) throw new Error(`Usage: worker.mjs ${Object.keys(COMMANDS).join(" | ")}`);
  const [program, args] = command();
  const env = { ...process.env, ...buildEnvironment() };
  process.exitCode =
    spawnSync(program, [...args, ...process.argv.slice(3)], { cwd: folder, env, stdio: "inherit" }).status ?? 1;
}
