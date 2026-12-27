import assert from "node:assert/strict";
import { test } from "node:test";
import { SortlineConfigError, choice, classifier, extract } from "sortline";

/** Something that the types forbid, as a caller without type checking can pass it. */
const untyped = (value?: unknown) => value as never;

const amount = extract.number(["a refund of {25} euros", "I paid {25}"]);
const orderId = extract.text(["my order number is {A-1043}", "order {A-1043}"]);

test("an extract gives the value, or undefined without one", () => {
  const text = "I paid €1,250 for order B-2291";
  const found = amount.classify({ text });
  assert.equal(found.value, 1250);
  assert.equal(found.text, "€1,250");
  assert.ok(found.confidence >= 0.5 && found.confidence <= 1);
  assert.equal(orderId.classify(text).value, "B-2291");
  assert.deepEqual(amount.classify("hello"), { value: undefined, text: undefined, confidence: 0 });
});

test("unlike rules out another kind of value", () => {
  const city = extract.text("the weather in {Paris}", { unlike: "the weather in Texas" });
  assert.equal(city.classify("the weather in Boston").value, "Boston");
  assert.equal(city.classify("the weather in Texas").value, undefined);
});

test("rejects unusable examples", () => {
  const testcases: [() => unknown, RegExp][] = [
    [() => extract.number([]), /at least one example/],
    [() => extract.number(untyped()), /takes phrases as strings/],
    [() => extract.number("{25}"), /no words next to the value/],
    [() => extract.number("paid {a lot}"), /not a number/],
    [() => extract.text("from {a} to {b}"), /one value in braces/],
    [() => extract.text("order {A-1}", { threshold: 2 }), /between 0 and 1/],
    [() => extract.text("order {A-1}", { unlike: untyped(1) }), /takes phrases as strings/],
  ];
  for (const [create, message] of testcases) {
    assert.throws(create, (error: Error) => {
      assert.ok(error instanceof SortlineConfigError, String(error));
      assert.match(error.message, message);
      return true;
    });
  }
  assert.throws(() => amount.classify(untyped({})), TypeError);
});

test("subjects finds unknown issues, and a choice tells which are known", () => {
  const topic = choice({
    billing: ["the invoice is wrong", "a wrong charge on my bill"],
    shipping: ["my parcel never arrived", "the delivery is late"],
  });
  const read = classifier({
    issues: extract.subjects(["{checkout} is failing", "{the site} times out", "{the total} is wrong"], {
      unlike: ["{it} works again"],
    }),
  });
  const label = (text: string) =>
    read
      .classify(text)
      .issues.value.map((issue) => [topic.classify(issue.text).value ?? "unknown", issue.name]);

  assert.deepEqual(label("checkout failing and site timeout"), [
    ["unknown", "checkout"],
    ["unknown", "site"],
  ]);
  assert.deepEqual(label("My invoice is wrong and the search times out."), [
    ["billing", "invoice"],
    ["unknown", "search"],
  ]);
  assert.deepEqual(label("The search works again"), []);
  assert.throws(() => extract.subjects("{checkout}"), SortlineConfigError);
  assert.throws(() => extract.subjects("it fails", { unlike: untyped(1) }), SortlineConfigError);
});
