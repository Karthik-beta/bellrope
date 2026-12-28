import assert from "node:assert/strict";
import { test } from "node:test";
import { PLANTED } from "../tests/gates/planted.mjs";
import { read } from "./lib.mjs";
import { misplaced, verdictOn } from "./planted.mjs";
import { failedSeeds, issueBody, seedText } from "./seeds.mjs";

const night = (/** @type {number} */ day, size = 1) => `## Night of ${day}\n\n${"x".repeat(size)}`;

test("every planted bug still fits the code, and there are at least ten that must be caught", () => {
  for (const planted of PLANTED) assert.equal(misplaced(planted, read(planted.file)), undefined);
  assert.ok(PLANTED.filter(({ missed }) => !missed).length >= 10);
  assert.equal(new Set(PLANTED.map(({ bug }) => bug)).size, PLANTED.length);
  const bug = { bug: "B", file: "f", find: "x" };
  assert.match(misplaced(bug, "y") ?? "", /0 times, not once/);
  assert.match(misplaced(bug, "x x") ?? "", /2 times, not once/);
});

test("a planted bug counts as caught only by a seed, and a surprise is a problem", () => {
  const caught = "seed 41, commit c\nseed 7, commit c\n";
  assert.deepEqual(verdictOn({ bug: "B" }, true, caught), { row: "| B | Caught | 8 |", problem: undefined });
  assert.match(verdictOn({ bug: "B" }, false, "").problem ?? "", /no seed caught it/);
  assert.match(verdictOn({ bug: "B" }, true, "error: broken").problem ?? "", /no seed did/);
  assert.equal(verdictOn({ bug: "B", missed: "why" }, false, "").problem, undefined);
  assert.match(verdictOn({ bug: "B", missed: "why" }, true, caught).problem ?? "", /catches it now/);
  assert.match(verdictOn({ bug: "B", saved: "a.txt" }, true, caught).problem ?? "", /doesn't show it any more/);
  assert.equal(verdictOn({ bug: "B", saved: "a.txt" }, true, `${caught}a.txt: why`).problem, undefined);
});

test("the issue has the shortest run of each seed, and keeps earlier nights only while it is open", () => {
  assert.deepEqual(failedSeeds("x\nseed 12, commit a\nseed 3, commit a\nseed 12, commit a\n"), ["12", "3"]);
  const text = seedText("12", "long\ncut down from 90 events to 4\nkey-0: why\nnote: run with `RUST_BACKTRACE=1`\n");
  assert.ok(text.includes("cut down from 90 events to 4\nkey-0: why\n```"));
  assert.ok(text.includes("BELLROPE_SEED=12 ") && !text.includes("long"));
  assert.ok(seedText("12", "it broke").includes("it broke"));
  const first = issueBody(undefined, night(1));
  const second = issueBody({ state: "open", body: first.replaceAll("\n", "\r\n") }, night(2));
  assert.ok(second.indexOf("Night of 2") < second.indexOf("Night of 1") && second.includes("Night of 1"));
  assert.ok(!issueBody({ state: "closed", body: first }, night(2)).includes("Night of 1"));
  const full = issueBody({ state: "open", body: issueBody(undefined, night(1, 40_000)) }, night(2, 40_000));
  assert.ok(full.length < 65_536 && !full.includes("Night of 1"));
});
