import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { afterFailure, branchOf, issueLines, landBatch, planOf } from "./land.mjs";

/** @typedef {import("./report.mjs").Failure} Failure */

const pull = {
  author: { login: "me" },
  state: "OPEN",
  isDraft: false,
  baseRefName: "main",
  mergeable: "MERGEABLE",
  title: "fix: x",
  body: "",
  headRefName: "fix/x",
  comments: /** @type {{ body: string }[]} */ ([]),
};
/** @param {number} number @param {string[]} paths @param {Partial<Parameters<typeof planOf>[0][number]>} [other] */
const candidate = (number, paths, other = {}) => ({
  pull: { ...pull, number, headRefOid: `head-${number}` },
  step: /** @type {const} */ ("merge"),
  threads: 0,
  files: paths.map((path) => ({ path, lines: 10 })),
  ...other,
});
/** @param {string | null} where @param {import("./report.mjs").Kind} [kind] @returns {Failure} */
const failure = (where, kind = "test") => ({
  code: "UNIT-001",
  job: null,
  step: "unit",
  kind,
  where,
  log: [],
  reproduce: "",
  fix: "",
  docs: "",
});

test("a batch leaves out what needs a look of its own, and says why", () => {
  /** @type {[ReturnType<typeof candidate>, RegExp][]} */
  const left = [
    [candidate(2, ["b"], { step: { stop: "me didn't write it" } }), /didn't write it/],
    [candidate(3, ["b"], { step: "wait" }), /aren't green/],
    [candidate(4, ["b"], { threads: 1 }), /threads/],
    [candidate(5, [".github/workflows/ci.yml"]), /workflows/],
    [candidate(6, ["fuzz/Cargo.lock"]), /lockfiles/],
    [candidate(7, ["b", "mise.toml"]), /dependencies/],
    [candidate(8, ["CHANGELOG.md"]), /release/],
    [candidate(9, ["tools/guard.mjs"]), /security/],
    [candidate(10, ["crates/core/src/engine.rs"]), /public API/],
    [candidate(11, ["crates/cloudflare/src/new.rs"]), /public API/],
    [candidate(12, ["b"], { files: [{ path: "b", lines: 301 }] }), /301 lines/],
    [candidate(13, ["c", "a"]), /#1 changes a too/],
  ];
  const found = planOf([candidate(1, ["a"]), ...left.map(([one]) => one), candidate(14, ["crates/x/src/pager.rs"])]);
  assert.deepEqual(
    found.batch.map(({ pull: { number } }) => number),
    [1, 14],
  );
  assert.equal(found.left.length, left.length);
  for (const [at, [one, why]] of left.entries()) {
    assert.equal(found.left[at]?.pr, one.pull.number);
    assert.match(found.left[at]?.why ?? "", why);
  }
});

test("only a pull request that explains every failure is dropped, otherwise the batch is halved", () => {
  const batch = [candidate(1, ["a.rs"]), candidate(2, ["b.rs"]), candidate(3, ["c.rs"])];
  /** @param {Failure[]} failures */
  const after = (...failures) => {
    const { drop, next } = afterFailure(batch, failures);
    return [drop, next.map((part) => part.map(({ pull: { number } }) => number))];
  };
  assert.deepEqual(after(failure("b.rs:7"), failure("b.rs"), failure(null, "infrastructure")), [2, [[1, 3]]]);
  for (const unclear of [[], [failure(null)], [failure("d.rs:1")], [failure("a.rs"), failure("b.rs")]])
    assert.deepEqual(after(...unclear), [undefined, [[1, 2], [3]]]);
});

test("the links to issues are kept, and comments aren't", () => {
  const body = "**Issue:** part of #17 and #20.\r\n<!-- closes #1 -->\nSee #3\nThis fixes #4\n**Issue:** none";
  assert.deepEqual(issueLines(body), ["Issue: part of #17 and #20.", "This fixes #4"]);
  assert.deepEqual(issueLines("Fixes #1\n<!-- <!-- closes #2 -->\nFixes #3\n<!-- never closed\nFixes #4"), [
    "Fixes #1",
    "Fixes #3",
  ]);
});

/**
 * A pretend GitHub in front of real repositories: `origin` is GitHub's copy, and `clone` the maintainer's.
 * @param {import("node:test").TestContext} t
 * @param {Record<number, { files: Record<string, string>, author?: string }>} changes what each pull request writes
 * @param {{ marks?: boolean, broken?: (prs: string[]) => Failure[] }} [behaviour] `marks` is whether GitHub marks
 * the originals as merged by itself. `broken` gives the failures of a batch of these pull requests
 */
function pretend(t, changes, { marks = true, broken = () => [] } = {}) {
  const folder = mkdtempSync(join(tmpdir(), "bellrope-land-"));
  t.after(() => rmSync(folder, { recursive: true, force: true, maxRetries: 5 }));
  const config = join(folder, "config");
  writeFileSync(config, "[user]\nname = Me\nemail = me@example.invalid\n");
  const env = { ...process.env, GIT_CONFIG_GLOBAL: config, GIT_CONFIG_NOSYSTEM: "1" };
  /** @param {string} name @param {string} [input] @returns {(...args: string[]) => string} */
  const gitIn =
    (name, input = "") =>
    (...args) =>
      execFileSync("git", args, { cwd: join(folder, name), env, input, encoding: "utf8", stdio: "pipe" }).trim();
  gitIn("")("init", "--quiet", "--bare", "--initial-branch=main", "origin");
  const [git, origin] = [gitIn("clone"), gitIn("origin")];
  /** Pushes a commit to a branch, as someone else would. @param {[string, string, Record<string, string>][]} commits */
  const push = (...commits) =>
    gitIn(
      "origin",
      commits
        .map(([branch, from, files]) => {
          const message = `fix: change ${branch}`;
          const changed = Object.entries(files).map(
            ([name, text]) => `M 644 inline ${name}\ndata ${text.length}\n${text}\n`,
          );
          const start = from ? `from refs/heads/${from}${from === branch ? "^0" : ""}\n` : "";
          return `commit refs/heads/${branch}\ncommitter Me <me@example.invalid> now\ndata ${message.length}\n${message}\n${start}${changed.join("")}\n`;
        })
        .join(""),
    )("fast-import", "--quiet", "--date-format=now");
  const numbers = Object.keys(changes).map(Number);
  push(
    ["main", "", { base: "1" }],
    ...numbers.map(
      (pr) => /** @type {[string, string, Record<string, string>]} */ ([`fix/${pr}`, "main", changes[pr]?.files ?? {}]),
    ),
  );
  gitIn("")("clone", "--quiet", "origin", "clone");

  /** @type {Map<number, import("./land.mjs").Whole>} */
  const pulls = new Map();
  /** @param {number} number @param {string} branch @param {Partial<import("./land.mjs").Whole>} [other] */
  const add = (number, branch, other = {}) => {
    mkdirSync(join(folder, "origin", "refs", "pull", String(number)), { recursive: true });
    writeFileSync(join(folder, "origin", "refs", "pull", String(number), "head"), `ref: refs/heads/${branch}\n`);
    pulls.set(number, { ...pull, comments: [], number, headRefName: branch, headRefOid: "", ...other });
  };
  /** @param {number} number */
  const get = (number) => {
    const found = pulls.get(number);
    assert.ok(found);
    const head = readFileSync(join(folder, "origin", "refs", "heads", found.headRefName), "utf8").trim();
    return Object.assign(found, { headRefOid: head });
  };
  for (const number of numbers)
    add(number, `fix/${number}`, {
      author: { login: changes[number]?.author ?? "me" },
      title: `fix: change ${number}`,
      body: `**Issue:** #9${number}`,
    });
  /** Merges in GitHub's copy, as its buttons do. @param {string} into @param {string} from */
  const mergeInto = (into, from) => {
    const tree = origin("merge-tree", "--write-tree", into, from);
    origin("update-ref", `refs/heads/${into}`, origin("commit-tree", tree, "-p", into, "-p", from, "-m", "Merge"));
  };
  /** @param {number} pr */
  const failures = (pr) => {
    const [kind, prs = ""] = get(pr).headRefName.split("/");
    return kind === "batch" ? broken(prs.split("-")) : [];
  };
  /** @type {string[]} */
  const calls = [];
  /** @type {string[]} */
  const said = [];
  const world = {
    origin,
    push,
    get,
    calls,
    said,
    /** Runs before each call to GitHub that changes something. @type {(call: string) => void} */
    before: () => {},
    /** Runs when the review threads are read. */
    reading: () => {},
    /** Runs while a program would sleep. */
    waiting: () => {},
    numbers: () => calls.filter((call) => /^(open|merge) /.test(call)),
  };
  /** @param {string} call */
  const act = (call) => {
    world.before(call);
    calls.push(call);
  };
  const hub = {
    repository: () => ({ owner: "me", me: "me", mergeCommits: true }),
    pull: get,
    /** @param {string} head */
    behind: (head) => Number(origin("rev-list", "--count", `${head}..main`)),
    /** @param {number} pr */
    checks: (pr) => [{ name: "passed", bucket: failures(pr).length > 0 ? "fail" : "pass" }],
    threads: () => {
      world.reading();
      return 0;
    },
    /** @param {number} pr */
    update(pr) {
      act(`update ${pr}`);
      mergeInto(get(pr).headRefName, "main");
      return "";
    },
    /** @param {number} pr @param {string} head */
    merge(pr, head) {
      act(`merge ${pr}`);
      const merged = get(pr);
      assert.equal(merged.headRefOid, head);
      assert.equal(hub.behind(head), 0, "merged something that wasn't tested");
      mergeInto("main", merged.headRefName);
      merged.state = "MERGED";
      if (marks)
        for (const other of pulls.values())
          if (other.state === "OPEN" && !origin("rev-list", `main..${other.headRefName}`)) other.state = "MERGED";
      return "";
    },
    batches: () => [...pulls.values()].filter(({ headRefName }) => headRefName.startsWith("batch/")).toReversed(),
    /** @param {string} branch @param {string} title @param {string} body */
    open(branch, title, body) {
      const number = 100 + hub.batches().length;
      act(`open ${number}`);
      add(number, branch, { title, body });
      return number;
    },
    /** @param {number} pr @param {string} body */
    comment(pr, body) {
      act(`comment ${pr} ${body}`);
      get(pr).comments.push({ body });
      return "";
    },
    /** @param {number} pr */
    close(pr) {
      act(`close ${pr}`);
      get(pr).state = "CLOSED";
      return "";
    },
    failures,
  };
  const tools = {
    hub,
    git,
    wait: () => {
      world.waiting();
      return Promise.resolve();
    },
    /** @param {string} text */
    say: (text) => {
      said.push(text);
    },
  };
  return Object.assign(world, {
    /** @param {number[]} given */
    run: (...given) => landBatch(given, false, tools),
    /** @param {number[]} given */
    dry: (...given) => landBatch(given, true, tools),
    /** @param {number} pr */
    landed: (pr) => origin("rev-list", `main..fix/${pr}`) === "",
  });
}

const two = { 1: { files: { a: "1" } }, 2: { files: { b: "1" } } };
/** @param {string[]} prs */
const brokenBy2 = (prs) => (prs.includes("2") ? [failure("b:1")] : []);
/** Without 2, the others still fail while there are three of them, and nothing says why.
 * @param {string[]} prs */
const brokenTwice = (prs) => (prs.length === 3 ? [failure(null)] : brokenBy2(prs));
/** @param {string[]} prs */
const brokenBy4 = (prs) => (prs.includes("4") ? [failure(null)] : []);
const four = { ...two, 3: { files: { c: "1" } }, 4: { files: { d: "1" } } };

test("two clean pull requests land with one run, and keep their commits, titles and issues", async (t) => {
  const world = pretend(t, two);
  assert.equal(await world.dry(1, 2), true);
  assert.deepEqual(world.calls, []);
  assert.equal(world.origin("for-each-ref", "refs/heads/batch"), "");

  assert.equal(await world.run(1, 2), true);
  assert.deepEqual(world.calls, ["open 100", "merge 100", "comment 1 Landed in #100", "comment 2 Landed in #100"]);
  assert.match(world.get(100).body, /- #1 fix: change 1\n {2}- Issue: #91\n- #2 fix: change 2/);
  const messages = world.origin("log", "--merges", "--reverse", "--format=%B", "main^2");
  assert.deepEqual(
    messages.split("\n").filter(Boolean),
    [1, 2].flatMap((pr) => [
      `Merge pull request #${pr} from fix/${pr}`,
      `fix: change ${pr}`,
      `Issue: #9${pr}`,
      "Signed-off-by: Me <me@example.invalid>",
    ]),
  );
  assert.deepEqual([1, 2].map(world.landed), [true, true]);
});

test("the pull request at fault is dropped, and after two failures the rest land one by one", async (t) => {
  const world = pretend(t, four, { broken: brokenTwice });
  assert.equal(await world.run(1, 2, 3, 4), false);
  assert.deepEqual(world.numbers(), ["open 100", "open 101", "merge 1", "merge 3", "merge 4"]);
  // Main moved each time, so the next one got main and was tested again.
  assert.ok(world.calls.includes("update 3") && world.calls.includes("update 4"));
  assert.deepEqual([1, 2, 3, 4].map(world.landed), [true, false, true, true]);
  assert.deepEqual([world.get(2).state, world.get(100).state], ["OPEN", "CLOSED"]);
});

test("an unclear failure halves the batch", async (t) => {
  const world = pretend(t, four, { broken: brokenBy4 });
  assert.equal(await world.run(1, 2, 3, 4), true);
  assert.deepEqual(world.numbers(), ["open 100", "open 101", "merge 101", "open 102", "merge 3", "merge 4"]);
});

test("a failure of CI itself blames nobody, and the batch waits for a person", async (t) => {
  let down = true;
  const broken = () => (down ? [failure(null, "infrastructure")] : []);
  const world = pretend(t, two, { broken });
  await assert.rejects(world.run(1, 2), /no pull request is at fault/);
  assert.equal(world.get(100).state, "OPEN");
  down = false;
  assert.equal(await world.run(1, 2), true);
  assert.deepEqual(world.numbers(), ["open 100", "merge 100"]);
});

test("pull requests from outside, and those that change the same file, stay out of a batch", async (t) => {
  const world = pretend(t, {
    ...two,
    3: { files: { c: "1" }, author: "guest" },
    4: { files: { a: "2" } },
  });
  assert.equal(await world.run(1, 2, 3, 4), true);
  assert.deepEqual([1, 2, 3, 4].map(world.landed), [true, true, false, false]);
  assert.deepEqual([world.get(3).state, world.get(3).comments], ["OPEN", []]);
  assert.ok(world.said.includes("Left out 3: me didn't write it"));
  assert.ok(world.said.includes("Left out 4: #1 changes a too"));
  await assert.rejects(world.run(3, 4), /A batch needs two/);
});

test("when main moves, the batch gets it once, and nothing merges that wasn't tested", async (t) => {
  const world = pretend(t, two);
  let moves = 0;
  const move = () => world.push(["main", "main", { other: String((moves += 1)) }]);
  // First in the last moment, while the batch is looked at again. Then during the second test.
  world.reading = () => {
    if (world.calls.includes("open 100") && moves === 0) move();
  };
  world.waiting = () => {
    if (world.calls.includes("update 100")) move();
  };
  await assert.rejects(world.run(1, 2), /main moved twice/);
  assert.deepEqual(world.calls, ["open 100", "update 100"]);
  world.waiting = () => {};
  assert.equal(await world.run(1, 2), true);
  assert.deepEqual(world.calls.slice(2, 4), ["update 100", "merge 100"]);
});

test("a run that was stopped goes on where it was", async (t) => {
  const world = pretend(t, two, { marks: false });
  for (const stop of ["open 100", "merge 100", "close 1"]) {
    world.before = (call) => {
      if (call === stop) throw new Error("stopped");
    };
    await assert.rejects(world.run(1, 2), /stopped/, stop);
  }
  world.before = () => {};
  assert.equal(await world.run(1, 2), true);
  // This GitHub doesn't mark the originals as merged, so they are closed.
  assert.deepEqual(world.calls, [
    "open 100",
    "merge 100",
    "comment 1 Landed in #100",
    "close 1",
    "comment 2 Landed in #100",
    "close 2",
  ]);
});

test("a stopped run remembers a batch that failed, and a changed pull request gets a new one", async (t) => {
  const world = pretend(t, { ...two, 3: { files: { c: "1" } } }, { broken: brokenBy2 });
  world.before = (call) => {
    if (call === "merge 101") throw new Error("stopped");
  };
  await assert.rejects(world.run(1, 2, 3), /stopped/);
  await assert.rejects(world.run(1, 2, 3), /stopped/);
  assert.deepEqual(world.numbers(), ["open 100", "open 101"]);
  world.push(["fix/3", "fix/3", { c: "2" }]);
  world.before = () => {};
  assert.equal(await world.run(1, 2, 3), false);
  assert.deepEqual(world.numbers(), ["open 100", "open 101", "open 102", "open 103", "merge 103"]);
  assert.equal(world.get(101).state, "CLOSED");
  assert.equal(world.origin("show", "main:c"), "2");
});

test("a batch's branch depends on its pull requests and their commits only", () => {
  const batch = [candidate(1, ["a"]), candidate(2, ["b"])];
  assert.match(branchOf(batch), /^batch\/1-2\/[0-9a-f]{8}$/);
  assert.equal(branchOf(batch), branchOf(structuredClone(batch)));
  const [first, second] = batch;
  assert.ok(first && second);
  assert.notEqual(branchOf(batch), branchOf([first, { ...second, pull: { ...second.pull, headRefOid: "new" } }]));
});
