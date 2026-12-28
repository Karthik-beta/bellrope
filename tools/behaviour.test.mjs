import assert from "node:assert/strict";
import { test } from "node:test";
import { BEHAVIOUR, compare, parse, statement, verdict } from "./behaviour.mjs";
import { checksFor } from "./check.mjs";

const PLAIN = {
  contacts: [
    [101, "1/0", 0],
    [102, "1/1", 60000],
  ],
  end: "unanswered in round 1",
  pressed: [],
};
const DOCS = "| ENG-4 | Nothing leaves after the end |";

/** Three seeds, with seed 1 changed.
 * @param {object} [alert] @param {number} [rows] */
const side = (alert = {}, rows = 9, format = 1) =>
  [
    { format, seeds: 3 },
    ...[0, 1, 2].map((seed) => ({
      seed,
      rows: seed === 1 ? rows : 9,
      alerts: { "key-0": { ...PLAIN, ...(seed === 1 ? alert : {}) } },
    })),
  ]
    .map((line) => JSON.stringify(line))
    .join("\n");

/** @param {string} now @param {string} [body] */
const judge = (now, body = "") => verdict(compare(parse(side(), 0, 3), parse(now, 0, 3)), statement(body, DOCS));

const OTHERS = side({
  contacts: [
    [102, "1/0", 0],
    [101, "1/1", 60000],
  ],
});

test("no change is 0 of all", () => {
  const found = judge(side());
  assert.equal(found.failed, false);
  assert.equal(found.text, "0 of 3 histories changed");
});

test("another person fails, with the smallest example and the line to add", () => {
  const { failed, text } = judge(OTHERS);
  assert.ok(failed);
  assert.match(
    text,
    /^1 of 3 histories changed\nwho is contacted: 1, 0 of them without faults\. Smallest: seed 1, key-0/,
  );
  assert.match(text, /base: 101 \(round\/step 1\/0\), 102/);
  assert.match(text, /behaviour\.mjs --seed 1\n/);
  assert.match(text, /^Behaviour changed: ENG-4$/m);
});

test("a difference that only shows with faults says so", () => {
  assert.match(judge(OTHERS).text, /^Without faults, nobody else is contacted/m);
  // Seed 0 has no faults.
  const calm = verdict(
    compare(
      parse(side(), 0, 3),
      parse(
        side().replaceAll('"seed":0', '"seed":9').replaceAll('"seed":1', '"seed":0').replaceAll('"seed":9', '"seed":1'),
        0,
        3,
      ),
    ),
    statement("", DOCS),
  );
  assert.doesNotMatch(calm.text, /Without faults, nobody/);
});

test("another end fails", () => {
  for (const change of [{ end: "resolved in round 1" }, { pressed: [1] }]) {
    const found = judge(side(change));
    assert.ok(found.failed);
    assert.match(found.text, /how an alert ends: 1, /);
  }
});

test("another time or other rows alone are only reported", () => {
  const later = judge(
    side({
      contacts: [
        [101, "1/0", 5],
        [102, "1/1", 60000],
      ],
    }),
  );
  assert.equal(later.failed, false);
  assert.match(later.text, /only the timing: 1, /);
  const more = judge(side({}, 10));
  assert.equal(more.failed, false);
  assert.match(more.text, /rows written: 1, .*all alerts\n {2}base: 9\n {2}now: {2}10/);
});

test("an intended change passes only with a requirement that exists", () => {
  assert.equal(judge(OTHERS, "**Behaviour changed:** ENG-4, the order").failed, false);
  for (const body of [
    "Behaviour changed: none",
    "Behaviour changed: NONE-1",
    "<!-- never closed\nBehaviour changed: ENG-4",
    "Behaviour changed:\nENG-4",
    "ENG-4",
    "<!-- Behaviour changed: ENG-4 -->",
  ])
    assert.ok(judge(OTHERS, body).failed, body);
});

test("a missing seed, another format or no header is an error, and never no change", () => {
  const short = side().split("\n").slice(0, -1).join("\n");
  assert.throws(() => parse(short, 0, 3), /seed 2 is missing/);
  assert.throws(() => parse(side({}, 9, 2), 0, 3), /format 2/);
  assert.throws(() => parse("", 0, 3), /format undefined/);
});

test("not comparable says so and fails, until the text says what is expected", () => {
  const reason = { reason: "the base: the base has no simulator that writes histories" };
  const found = verdict(reason, statement("", DOCS));
  assert.ok(found.failed);
  assert.match(found.text, /^Not comparable, so nothing was compared: .*no simulator/);
  assert.doesNotMatch(found.text, /0 of/);
  assert.equal(verdict(reason, statement("Behaviour changed: none", DOCS)).failed, false);
});

test("a change to the core, the adapter or the dependencies is compared, and documents aren't", () => {
  for (const file of ["crates/core/src/engine.rs", "crates/cloudflare/src/alert.rs", "Cargo.lock"]) {
    assert.match(file, BEHAVIOUR);
    assert.ok(
      checksFor([file]).some(({ name }) => name === "behaviour"),
      file,
    );
  }
  assert.ok(!checksFor(["README.md", "docs/engine.md"]).some(({ name }) => name === "behaviour"));
});
