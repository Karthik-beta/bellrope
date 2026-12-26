// Compares installed tools with the pins in mise.toml, and checks that Verus, vstd and Rust match.
import { spawnSync } from "node:child_process";
import { isMain, read, report } from "./lib.mjs";

/** The pins in the [tools] section, by short name.
 * @param {string} text
 * @returns {Record<string, string>} */
export function pins(text) {
  const section = (text.split(/^\[tools\]$/m)[1] ?? "").split(/^\[/m)[0] ?? "";
  return Object.fromEntries(
    [...section.matchAll(/^"?([\w:/.-]+?)"?\s*=\s*(?:\{.*?version\s*=\s*)?"([^"]+)"/gm)].map(([, name, version]) => [
      name?.split("/").pop() ?? "",
      version ?? "",
    ]),
  );
}

/** `installed` maps each tool to the text its version command printed.
 * @param {Record<string, string>} wanted
 * @param {Record<string, string>} installed
 * @param {string | undefined} vstd */
export function mismatches(wanted, installed, vstd) {
  const found = Object.entries(wanted)
    .filter(
      ([name, version]) =>
        !new RegExp(`(^|[^\\d.])${version.replaceAll(".", "\\.")}([^\\d.]|$)`, "m").test(installed[name] ?? ""),
    )
    .map(
      ([name, version]) =>
        `${name}: mise.toml pins ${version}, but this machine has ${(installed[name] ?? "").match(/\d+\.\d+[\w.-]*/)?.[0] ?? "none"}`,
    );
  const day = (wanted.verus ?? "").split(".").slice(1, 4).join("-");
  if (!vstd?.includes(day))
    found.push(`vstd: ${vstd} does not match Verus ${wanted.verus}. Use the vstd release from ${day}`);
  const needs = installed.verus?.match(/Toolchain:\s*(\d+\.\d+\.\d+)/)?.[1];
  if (needs && needs !== wanted.rust)
    found.push(`rust: Verus ${wanted.verus} needs Rust ${needs}, but mise.toml pins ${wanted.rust}`);
  return found;
}

if (isMain(import.meta.url)) {
  const wanted = pins(read("mise.toml"));
  const installed = Object.fromEntries(
    Object.keys(wanted).map((name) => [
      name,
      spawnSync(name === "rust" ? "rustc" : name, ["--version"], { encoding: "utf8" }).stdout ?? "",
    ]),
  );
  report(mismatches(wanted, installed, read("crates/core/Cargo.toml").match(/^vstd\b.*?"=([^"]+)"/m)?.[1]));
}
