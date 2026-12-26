import assert from "node:assert/strict";
import { test } from "node:test";
import { pages, relink } from "./wiki.mjs";

test("links lead to wiki pages or to the repository", () => {
  const text = "[a](../prd.md#goals) [b](../../ROADMAP.md) [c](https://x.dev/y.md) [d](#here)";
  assert.equal(
    relink("docs/guides/fix.md", text),
    "[a](prd#goals) [b](https://github.com/Karthik-beta/bellrope/blob/main/ROADMAP.md) [c](https://x.dev/y.md) [d](#here)",
  );
});

test("each document becomes a page, listed on the home page", () => {
  const made = pages(["docs/prd.md", "docs/guides/fix.md", "docs/guides/.gitkeep"], () => "# A title\n");
  assert.deepEqual(Object.keys(made), ["Home", "prd", "guides-fix"]);
  assert.match(made["Home"] ?? "", /To propose a change/);
  assert.match(made["Home"] ?? "", /\[A title\]\(guides-fix\)/);
});
