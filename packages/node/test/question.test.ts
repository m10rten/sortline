import assert from "node:assert/strict";
import { test } from "node:test";
import { SortlineConfigError, and, choice, classifier, field, noul, sortline } from "sortline";

/** Something that the types forbid, as a caller without type checking can pass it. */
const untyped = (value?: unknown) => value as never;

const team = choice({
  billing: ["wrong charge on my invoice", "payment problem"],
  shipping: ["where is my parcel", "the box was empty"],
  tech: ["the product does not work", "I get an error"],
});
const refund = noul({
  yes: ["I want a refund", "give me my money back"],
  no: ["I do not want a refund", "a replacement is fine"],
});

test("a yes or no question answers yes, no or unclear", () => {
  const needsInfo = noul({
    yes: ["what do you need from me", "which details are missing"],
    no: ["here is my order number", "I have attached the invoice"],
  });
  const testcases: [string, boolean | undefined][] = [
    ["which details do you need", true],
    ["my order number is 12345", false],
    ["hello", undefined],
    ["", undefined],
  ];
  for (const [text, expected] of testcases) {
    const { value, confidence, scores } = needsInfo.classify(text);
    assert.equal(value, expected, text);
    assert.equal(confidence, expected === undefined ? 0 : scores[0].confidence, text);
    assert.deepEqual(scores.map(({ label }) => label).sort(), ["no", "yes"], text);
  }
});

test("a message that says both yes and no is unclear", () => {
  const answer = refund.classify("I want a refund for the lamp. For the chair a replacement is fine.");
  assert.equal(answer.value, undefined);
  assert.equal(answer.confidence, 0);
  assert.ok(answer.scores.every(({ confidence }) => confidence >= 0.5));
});

test("a split gives every part its text and its own answer", () => {
  const text = "Where is my parcel? There is also a wrong charge on my invoice.";
  const parts = team.split({ text });
  assert.deepEqual(
    parts.map(({ text, value }) => [text, value]),
    [
      ["Where is my parcel?", "shipping"],
      ["There is also a wrong charge on my invoice.", "billing"],
    ],
  );
  for (const { text, ...answer } of parts) assert.deepEqual(answer, team.classify(text));
});

test("a classifier gives the answers of its questions", () => {
  const triage = classifier({ team, refund });
  const text = "The box arrived empty and I want my money back";
  const answers = triage.classify({ text });
  assert.equal(answers.team.value, "shipping");
  assert.equal(answers.refund.value, true);
  assert.deepEqual(answers, { team: team.classify(text), refund: refund.classify(text) });
});

test("a router can use the answers", () => {
  const triage = classifier({ team, refund });
  const router = sortline({
    routes: [
      {
        name: "refund-shipping",
        when: and(field("refund").eq(true), field("team").eq("shipping")),
        priority: 1,
      },
      { name: "shipping", when: field("team").eq("shipping") },
    ],
    fallback: { name: "human" },
  });
  const testcases = [
    ["The box arrived empty and I want my money back", "refund-shipping"],
    ["where is my parcel", "shipping"],
    ["hello", "human"],
  ];
  for (const [text, expected] of testcases) {
    const answers = triage.classify(text);
    const input = { text, team: answers.team.value, refund: answers.refund.value };
    assert.equal(router.route(input).route, expected, text);
  }
});

test("options apply to one question", () => {
  const labels = { stock: "the zorp is gone", other: "good morning" };
  const text = "the blicket is gone";
  const { plain, strict, taught } = classifier({
    plain: choice(labels),
    strict: choice(labels, { threshold: 1 }),
    taught: choice(labels, { threshold: 1, synonyms: [["zorp", "blicket"]] }),
  }).classify(text);
  assert.ok(plain.scores[0].confidence < 1);
  assert.equal(strict.value, undefined);
  assert.equal(taught.value, "stock");
});

test("clues tell what a question is about", () => {
  const examples = {
    yes: ["it works again", "the problem is solved"],
    no: ["it still does not work", "the problem is back"],
  };
  const text = "The problem with the invoice is solved, thanks. The lamp still does not work.";
  const { all, invoice, lamp, chair } = classifier({
    all: noul(examples),
    invoice: noul(examples, { clues: "invoice" }),
    lamp: noul(examples, { clues: ["lamp", "bulb"] }),
    chair: noul(examples, { clues: ["chair"] }),
  }).classify(text);
  assert.deepEqual(
    [all.value, invoice.value, lamp.value, chair.value],
    [undefined, true, false, undefined],
  );
});

test("rejects unusable questions", () => {
  const testcases: [() => unknown, RegExp][] = [
    [() => choice({}), /at least one label/],
    [() => choice(untyped()), /at least one label/],
    [() => choice({ a: [] }), /"a" has no examples/],
    [() => choice({ a: untyped([1]) }), /"a" takes phrases as strings/],
    [() => choice({ a: "hi" }, { threshold: 2 }), /between 0 and 1/],
    [() => choice({ a: "cancel it", b: "cancel it" }), /"a" and "b" clash: both match "cancel it"/],
    [() => noul(untyped({ yes: "I agree" })), /"no" takes phrases as strings/],
    [() => choice({ a: "hi" }, { clues: ["?"] }), /Clue "\?" has no words/],
    [() => choice({ a: "hi" }, { clues: untyped([1]) }), /clues of choice\(\) takes phrases/],
    [() => classifier({}), /needs questions/],
    [() => classifier({ team: untyped({ a: "hi" }) }), /"team" must be a question/],
  ];
  for (const [create, message] of testcases) {
    assert.throws(create, (error: Error) => {
      assert.ok(error instanceof SortlineConfigError, String(error));
      assert.match(error.message, message);
      return true;
    });
  }
});

test("rejects a message without text", () => {
  for (const question of [refund, classifier({ refund })]) {
    for (const input of [undefined, null, {}, { text: 5 }]) {
      assert.throws(() => question.classify(untyped(input)), TypeError);
    }
  }
  assert.throws(() => refund.split(untyped()), TypeError);
});
