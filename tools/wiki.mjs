// Writes docs/ as wiki pages. Usage: wiki.mjs FOLDER, where FOLDER is a clone of the wiki.
import { readdirSync, rmSync, writeFileSync } from "node:fs";
import { join, posix } from "node:path";
import { git, isMain, lines, read } from "./lib.mjs";

const REPO = "https://github.com/Karthik-beta/bellrope";
const SOURCE = /^docs\/.+\.md$/;

/** docs/decisions/0001-x.md becomes decisions-0001-x, because wiki pages have no folders.
 * @param {string} file */
export const pageName = (file) =>
  file
    .replace(/^docs\//, "")
    .replace(/\.md$/, "")
    .replaceAll("/", "-");

/** Points links between documents at wiki pages, and other relative links at the repository.
 * @param {string} file
 * @param {string} text */
export const relink = (file, text) =>
  text.replace(
    /\]\((?![a-z]+:|#|\/)([^)#\s]+)(#[^)\s]*)?\)/g,
    (_, /** @type {string} */ link, /** @type {string} */ anchor = "") => {
      const path = posix.normalize(posix.join(posix.dirname(file), link));
      return `](${SOURCE.test(path) ? pageName(path) : `${REPO}/blob/main/${path}`}${anchor})`;
    },
  );

/**
 * @param {string[]} files
 * @param {(file: string) => string} load
 * @returns {Record<string, string>}
 */
export function pages(files, load) {
  const documents = files.filter((file) => SOURCE.test(file));
  const list = documents.map(
    (file) => `- [${load(file).match(/^# (.+)$/m)?.[1] ?? pageName(file)}](${pageName(file)})`,
  );
  const home = `# Bellrope\n\nThis wiki is a readable copy of the project's documents, updated after each merge. Edits made here are overwritten.\n\n**To propose a change,** edit the file in [\`docs/\`](${REPO}/tree/main/docs) and open a pull request.\n\n${list.join("\n")}\n`;
  /** @param {string} file */
  const copy = (file) => `${relink(file, load(file)).trimEnd()}\n\n---\n[Source](${REPO}/blob/main/${file})\n`;
  return { Home: home, ...Object.fromEntries(documents.map((file) => [pageName(file), copy(file)])) };
}

if (isMain(import.meta.url)) {
  const folder = process.argv[2];
  if (!folder) throw new Error("Usage: wiki.mjs FOLDER");
  for (const name of readdirSync(folder)) if (name.endsWith(".md")) rmSync(join(folder, name));
  for (const [name, text] of Object.entries(pages(lines(git("ls-files", "docs")), read)))
    writeFileSync(join(folder, `${name}.md`), text);
}
