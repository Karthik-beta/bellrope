// Stands in for an agent: runs the guide's commands exactly as written, with the key from the task.
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";

const [, id = ""] = readFileSync(0, "utf8").match(/key ([\w-]+)/) ?? [];
const commands = [...readFileSync("GUIDE.md", "utf8").matchAll(/^```sh\n([\s\S]*?)^```/gm)].map(([, text]) => text);
const script = commands.join("\n").replaceAll("database-down", id);
process.exitCode = spawnSync("sh", ["-e", "-c", script], { stdio: "inherit" }).status ?? 1;
