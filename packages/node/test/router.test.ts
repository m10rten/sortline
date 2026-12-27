import assert from "node:assert/strict";
import { test } from "node:test";
import {
  SortlineConfigError,
  and,
  field,
  intent,
  not,
  or,
  sortline,
  type Condition,
  type DispatchContext,
} from "sortline";

/** Something that the types forbid, as a caller without type checking can pass it. */
const untyped = (value?: unknown) => value as never;

const refund = intent.like(["I want a refund", "give me my money back"]);
const hello = intent.like(["user says hello", "good morning"]);

test("classifies a message and explains why", () => {
  const router = sortline({
    routes: [
      { name: "greeting", when: hello },
      { name: "refund", when: and(field("channel").eq("email"), refund) },
    ],
    fallback: { name: "human" },
  });

  const decision = router.route({ text: "can i get my money back please", channel: "email" });
  assert.equal(decision.route, "refund");
  assert.ok(decision.confidence > 0.5 && decision.confidence <= 1);
  const [winner, other] = decision.candidates;
  assert.equal(winner.confidence, decision.confidence);
  assert.equal(other.route, "greeting");
  assert.deepEqual(winner.evidence[0], {
    condition: 'field("channel").eq("email")',
    matched: true,
    confidence: 1,
    terms: [],
  });
  assert.equal(winner.evidence[1].terms[0], "money back");

  const unmatched = router.route("what is the weather like");
  assert.deepEqual({ ...unmatched, candidates: [] }, {
    matched: false,
    route: "human",
    confidence: 0,
    candidates: [],
  });
});

test("returns null without a match or fallback", () => {
  assert.equal(sortline({ routes: [{ name: "refund", when: refund }] }).route("hi").route, null);
});

test("reads fields from JavaScript values", () => {
  const date = new Date("2026-12-01");
  const input = {
    text: "Order 1042 arrived",
    plan: "Pro",
    customer: { tier: "gold", tags: ["VIP", 7, date] },
    total: 100,
    paid: false,
    date,
    nothing: null,
    big: 5n,
    invalid: new Date(NaN),
  };
  const testcases: [Condition, boolean][] = [
    [field("customer.tier").eq("gold"), true],
    [field("customer.tier.deeper").isNull(), true],
    [field("nothing.deeper").isNull(), true],
    [field("customer").isNotNull(), true],
    [field("customer").eq("gold"), false],
    [field("customer.tags").contains("vip"), true],
    [field("customer.tags").contains("vip", { caseSensitive: true }), false],
    [field("customer.tags").contains(7), true],
    [field("customer.tags").contains(date), true],
    [field("plan").eq("pro"), true],
    [field("plan").eq("pro", { caseSensitive: true }), false],
    [field("plan").ne("free"), true],
    [field("plan").in(["free", "pro"]), true],
    [field("plan").notIn(["free", "pro"]), false],
    [field("plan").like("p_o"), true],
    [field("plan").startsWith("PR"), true],
    [field("plan").endsWith("PR"), false],
    [field("total").gt(99), true],
    [field("total").gte(101), false],
    [field("total").lt(Infinity), true],
    [field("total").lte(99), false],
    [field("total").between(100, 200), true],
    [field("paid").eq(false), true],
    [field("date").gte(new Date("2026-12-01")), true],
    [field("date").between(new Date("2026-01-01"), new Date("2026-02-01")), false],
    [field("date").gt(0), false],
    [field("nothing").isNull(), true],
    [field("nothing").isNotNull(), false],
    [field("big").eq(5), false],
    [field("invalid").lt(new Date()), false],
    [field("text").matches(/order \d+/i), true],
    [field("text").matches(/order \d+/), false],
    [field("total").matches(/100/), false],
    [not(field("missing").matches(/x/)), true],
    [or(field("plan").eq("free"), field("total").eq(100)), true],
  ];
  for (const [when, expected] of testcases) {
    const router = sortline({ routes: [{ name: "route", when }] });
    assert.equal(router.route(input).matched, expected, JSON.stringify(when));
  }
});

test("a global regex gives the same answer every time", () => {
  const regex = /refund/g;
  const router = sortline({ routes: [{ name: "refund", when: field("text").matches(regex) }] });
  const decisions = [1, 2, 3].map(() => router.route("refund"));
  assert.deepEqual(decisions.map(({ matched }) => matched), [true, true, true]);
  assert.equal(decisions[0].candidates[0].evidence[0].condition, 'field("text").matches(/refund/g)');
});

test("dispatches to the deepest handler", async () => {
  const calls: unknown[] = [];
  const handle = (name: string) => async ({ input, decision }: DispatchContext) => {
    await null;
    calls.push([name, input.text, decision.route]);
  };
  const router = sortline({
    routes: [
      {
        name: "error",
        handle: handle("error"),
        routes: [
          { name: "user", when: intent.like(["wrong password", "invalid email address"]) },
          {
            name: "system",
            when: intent.like(["out of memory", "connection refused"]),
            handle: handle("system"),
          },
        ],
      },
      { name: "greeting", when: hello },
    ],
    fallback: { name: "human", handle: handle("human") },
  });
  const testcases: [string, string, string?][] = [
    ["connection refused", "error.system", "system"],
    ["wrong password", "error.user", "error"],
    ["what is for lunch", "human", "human"],
    ["good morning", "greeting"],
  ];
  for (const [text, route, handler] of testcases) {
    calls.length = 0;
    const decision = await router.dispatch(text);
    assert.equal(decision.route, route);
    assert.deepEqual(calls, handler ? [[handler, text, route]] : []);
  }
});

test("passes on what a handler throws", async () => {
  const failure = new Error("mail server is down");
  const handle = () => {
    throw failure;
  };
  const router = sortline({ routes: [{ name: "refund", when: refund, handle }] });
  await assert.rejects(router.dispatch("I want a refund"), failure);
});

test("rejects unusable configuration", () => {
  const route = (when: Condition) => () => sortline({ routes: [{ name: "a", when }] });
  const testcases: [() => unknown, RegExp][] = [
    [() => sortline({ routes: [] }), /at least one route/],
    [() => sortline(untyped({})), /must be a list/],
    [route(untyped({ kind: "eq" })), /"a" needs a condition/],
    [route(untyped()), /"a" needs a condition/],
    [route((and as () => Condition)()), /empty/],
    [route(field("x").in([])), /empty/],
    [route(intent.like("user says")), /without words/],
    [route(intent.like("hi", { threshold: 2 })), /between 0 and 1/],
    [() => and(untyped(field("x"))), /and\(\) needs a condition/],
    [() => intent.like(untyped([1])), /phrases as strings/],
    [() => field(""), /name of a field/],
    [() => field("x").eq(untyped({})), /field\("x"\)\.eq\(\) takes a string/],
    [() => field("x").gt(untyped("5")), /takes a number or valid date/],
    [() => field("x").gt(new Date(NaN)), /takes a number or valid date/],
    [() => field("x").between(1, untyped(new Date())), /two numbers or two valid dates/],
    [() => field("x").matches(untyped("x")), /takes a RegExp/],
    [() => sortline({ routes: [{ name: "a", when: refund, handle: untyped("x") }] }), /must be a function/],
    [
      () => sortline({ routes: [{ name: "a", when: hello }, { name: "b", when: hello }] }),
      /"a" and "b" clash: both match "user says hello"/,
    ],
  ];
  for (const [create, message] of testcases) {
    assert.throws(create, (error: Error) => {
      assert.ok(error instanceof SortlineConfigError, String(error));
      assert.match(error.message, message);
      return true;
    });
  }
});

test("rules separate routes that share an intent", () => {
  const launch = new Date("2027-01-01");
  const router = sortline({
    routes: [
      { name: "before", when: and(hello, field("date").lt(launch)) },
      { name: "after", when: and(hello, field("date").gte(launch), not(field("id").matches(/^t/))) },
      { name: "test", when: and(hello, field("date").gte(launch), field("id").matches(/^t/)) },
    ],
  });
  const route = (date: string, id: string) =>
    router.route({ text: "hello", date: new Date(date), id }).route;
  assert.equal(route("2026-12-31", "a"), "before");
  assert.equal(route("2027-01-01", "a"), "after");
  assert.equal(route("2027-01-01", "t"), "test");
});

test("chooses a route by confidence", () => {
  const router = sortline({
    routes: [
      { name: "pay", when: refund, threshold: 0.9, priority: 1 },
      { name: "confirm", when: refund },
    ],
  });
  assert.equal(router.route("I want a refund").route, "pay");
  assert.equal(router.route("a refund please").route, "confirm");
});

test("rejects an input without text", () => {
  const router = sortline({ routes: [{ name: "refund", when: refund }] });
  for (const input of [undefined, null, {}, { text: 5 }]) {
    assert.throws(() => router.route(untyped(input)), TypeError);
  }
});
