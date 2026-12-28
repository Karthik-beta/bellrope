import assert from "node:assert/strict";
import { test } from "node:test";
import { commandFor, ran, testList, wrongInput } from "./deflake.mjs";
import { issueStep, issueText, weekOf } from "./flaky.mjs";
import { failuresOf, markKnown, summary } from "./report.mjs";

const unit = { name: "unit", fix: "Correct it", kind: /** @type {const} */ ("test") };
const NEXTEST = `
        FAIL [   0.575s] (16/17) bellrope-cloudflare::engine every_action_matches_the_model
  stdout ───
────────────
     Summary [   1.002s] 17 tests run: 16 passed, 1 failed, 0 skipped
        FAIL [   0.575s] (16/17) bellrope-cloudflare::engine every_action_matches_the_model
     TIMEOUT [  60.000s] ( 3/17) bellrope-core engine::tests::it_ends
`;
const SEED = `cc ${"0a".repeat(32)}`;
const PROPTEST = `        FAIL [   0.010s] (1/3) bellrope-core::properties a_step_never_passes_the_end_of_its_plan
    proptest: Saving this and future failures in /workspace/crates/core/tests/properties.proptest-regressions
    proptest: If this test was run on a CI system, you may wish to add the following line to your copy of the file. (You may need to create it.)
    ${SEED}
    minimal failing input: now_ms = 3
`;

test("a failure names each test once, for both kinds of test", () => {
  assert.deepEqual(failuresOf(unit, NEXTEST)[0]?.tests, ["every_action_matches_the_model", "it_ends"]);
  const node =
    "✔ fine (1ms)\n✖ failing tests:\n\ntest at a.test.ts:1:1\n\u001B[31m✖ no answer (yet) counts (20.05ms)\u001B[39m\n";
  assert.deepEqual(failuresOf(unit, `✖ no answer (yet) counts (20.05ms)\n${node}`)[0]?.tests, [
    "no answer (yet) counts",
  ]);
  assert.equal(failuresOf(unit, "error: no compiler")[0]?.tests, undefined);
});

test("a failing input of a random test is kept, with the file it belongs in", () => {
  const [failure] = failuresOf(unit, PROPTEST);
  assert.equal(failure?.input, SEED);
  assert.match(failure?.fix ?? "", /crates\/core\/tests\/properties\.proptest-regressions/);
  assert.equal(failuresOf(unit, NEXTEST)[0]?.input, undefined);
});

/** @typedef {import("./report.mjs").Failure} Failure */
/** @param {Partial<Failure>} [other] @returns {Failure} */
const failure = (other) => ({
  code: "JOURNEY-001",
  job: "check (journey)",
  step: "journey",
  kind: "test",
  where: null,
  log: [],
  reproduce: "",
  fix: "",
  docs: "",
  ...(other?.kind === "infrastructure" || other?.step ? {} : { tests: ["a"] }),
  ...other,
});
const green = { number: 2, passed: true, failures: [] };
/** @param {...Failure} failures */
const red = (...failures) => ({ number: 1, passed: false, failures });
let id = 0;
/** @param {Partial<import("./flaky.mjs").Run>} other @returns {import("./flaky.mjs").Run} */
const run = (other) => {
  id += 1;
  return {
    id,
    url: `u${id}`,
    event: "pull_request",
    head: "h",
    at: `2026-12-2${id % 10}T00:00:00Z`,
    attempts: [],
    ...other,
  };
};
/** @param {import("./flaky.mjs").Run[]} runs */
const flakyNames = (...runs) => weekOf(runs).flaky.map(({ name }) => name);

test("a test is flaky if it passed when repeated, or passed and failed on one commit", () => {
  assert.deepEqual(flakyNames(run({ attempts: [red(failure({ kind: "flaky", tests: ["a", "b"] }))] })), ["a", "b"]);
  assert.deepEqual(flakyNames(run({ attempts: [red(failure()), green] })), ["a"]);
  // Each of the two jobs passed once.
  assert.deepEqual(
    flakyNames(run({ attempts: [red(failure()), red(failure({ job: "check (rust)", tests: ["b"] }))] })),
    ["a", "b"],
  );
  // On main, the weekly run tests the same commit as the push.
  const push = run({ event: "push", attempts: [red(failure())] });
  assert.deepEqual(flakyNames(push, run({ event: "schedule", attempts: [green] })), ["a"]);
  // A check without test names counts as a whole.
  assert.deepEqual(flakyNames(run({ attempts: [red(failure({ step: "mutants" })), green] })), ["mutants"]);
});

test("a real failure isn't flaky, and neither is a pull request that was tested with another main", () => {
  assert.deepEqual(flakyNames(run({ attempts: [red(failure()), red(failure())] })), []);
  assert.deepEqual(flakyNames(run({ attempts: [red(failure())] }), run({ attempts: [green] })), []);
  assert.deepEqual(flakyNames(run({ attempts: [red(failure({ kind: "rule" })), green] })), []);
  // Nothing says that the job passed: the report is missing, or an earlier job stopped it.
  assert.deepEqual(flakyNames(run({ attempts: [red(failure()), { number: 1, passed: false, failures: null }] })), []);
  const stopped = failure({ kind: "infrastructure", job: "plan" });
  assert.deepEqual(flakyNames(run({ attempts: [red(failure()), red(stopped)] })), []);
});

test("machine trouble and real cases of random tests are listed apart", () => {
  const trouble = failure({ kind: "infrastructure", step: "Build the dev container" });
  const found = weekOf([
    run({ attempts: [red(trouble), green] }),
    run({ attempts: [red(failure({ input: SEED })), green] }),
    run({ attempts: [red(failure({ input: SEED, kind: "flaky" }))] }),
  ]);
  assert.deepEqual(found.flaky, []);
  assert.deepEqual(
    found.trouble.map(({ name }) => name),
    ["Build the dev container"],
  );
  assert.deepEqual(
    found.inputs.map(({ name, seen }) => [name, seen.length]),
    [["a", 2]],
  );
});

test("the issue says how often, when and where, and a name can't leave its place", () => {
  const runs = [
    run({ at: "2026-12-22T01:00:00Z", url: "first", attempts: [red(failure({ tests: ["a|b`c\nd"] })), green] }),
    run({ at: "2026-12-25T01:00:00Z", url: "last", attempts: [red(failure({ tests: ["a|b`c\nd"] })), green] }),
    run({ at: "2026-12-26T01:00:00Z", attempts: [green] }),
    run({ at: "2026-12-26T01:00:00Z", attempts: [{ number: 1, passed: false, failures: null }] }),
  ];
  const text = issueText(runs, weekOf(runs));
  assert.match(
    text,
    /^\| `a b c d` \| journey \| 2 of 4 \| 2026-12-22 \| 2026-12-25 \| \[1\]\(first\/attempts\/1\), \[2\]\(last\/attempts\/1\) \|$/m,
  );
  assert.match(text, /1 failed run left no report/);
  assert.match(issueText([], weekOf([])), /Nothing to report/);
});

test("one issue is opened only for a finding, and is never left closed with one", () => {
  const nothing = weekOf([]);
  const trouble = weekOf([run({ attempts: [red(failure({ kind: "infrastructure" }))] })]);
  const found = weekOf([run({ attempts: [red(failure({ kind: "flaky" }))] })]);
  assert.equal(issueStep(undefined, nothing), "none");
  assert.equal(issueStep(undefined, trouble), "none");
  assert.equal(issueStep(undefined, found), "open");
  assert.equal(issueStep({ number: 1, state: "open" }, nothing), "update");
  assert.equal(issueStep({ number: 1, state: "closed" }, nothing), "update");
  assert.equal(issueStep({ number: 1, state: "closed" }, found), "reopen");
});

test("a known flaky test is marked, and still counts as a failure", () => {
  const all = [
    failure({ tests: ["a"], fix: "x" }),
    failure({ tests: ["a", "b"], fix: "x" }),
    failure({ tests: ["b"], fix: "x" }),
  ];
  const marked = markKnown(all, ["a"]);
  assert.deepEqual(
    marked.map(({ known_flaky: names }) => names),
    [["a"], ["a"], undefined],
  );
  assert.match(marked[0]?.fix ?? "", /Don't change code/);
  assert.deepEqual([marked[1]?.fix, marked[2]?.fix], ["x", "x"]);
  const text = summary({ schema: 1, head: "h", behind_main: 0, conflicts: false, overlaps: [], failures: marked });
  assert.match(text, /# Failures: 3/);
  assert.match(text, /- Known to be flaky: `a`/);
});

test("only a real test can be repeated, at most 50 times", () => {
  const list = testList();
  assert.equal(new Set(list.map(({ name }) => name)).size, list.length, "two tests have the same name");
  const name = "a_step_never_passes_the_end_of_its_plan";
  assert.equal(wrongInput(name, "50", list), undefined);
  for (const runs of ["0", "51", "", "1e1", "-1", "5;ls"]) assert.match(wrongInput(name, runs, list) ?? "", /1 to 50/);
  for (const wrong of ["", "a_step", "$(ls)", "--help"]) assert.match(wrongInput(wrong, "1", list) ?? "", /no test/);
  const rust = commandFor({ file: "crates/core/tests/properties.rs", name });
  assert.ok(rust.includes(`test(/(^|::)${name}$/)`) && rust.join(" ").includes("--retries 0"));
  const script = commandFor({ file: "tests/a.test.ts", name: "sent (once)" });
  assert.deepEqual(script.slice(1), ["--test", "--test-name-pattern=^sent \\(once\\)$", "tests/a.test.ts"]);
});

test("a run in which no test ran is no clean run", () => {
  assert.ok(ran("✔ a (1ms)\nℹ tests 1\nℹ pass 1\n"));
  assert.ok(ran("     Summary [   0.1s] 1 test run: 1 passed, 80 skipped"));
  assert.ok(!ran("ℹ tests 0\nℹ pass 0\n"));
  assert.ok(!ran("     Summary [   0.1s] 0 tests run: 0 passed, 80 skipped"));
});
