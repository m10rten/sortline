import assert from "node:assert/strict";
import { test } from "node:test";
import { SortlineConfigError, extract } from "sortline";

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

test("rejects unusable examples", () => {
  const testcases: [() => unknown, RegExp][] = [
    [() => extract.number([]), /at least one example/],
    [() => extract.number(untyped()), /takes phrases as strings/],
    [() => extract.number("{25}"), /no words next to the value/],
    [() => extract.number("paid {a lot}"), /not a number/],
    [() => extract.text("from {a} to {b}"), /one value in braces/],
    [() => extract.text("order {A-1}", { threshold: 2 }), /between 0 and 1/],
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
