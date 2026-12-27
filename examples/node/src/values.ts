import { and, classifier, extract, field, intent, noul, sortline } from "sortline";

const examples = {
  yes: ["it works again", "the problem is solved", "that fixed it"],
  no: ["it still does not work", "the problem is back", "that did not help"],
};

const read = classifier({
  // The braces show where the value is and what it looks like.
  amount: extract.number(["a refund of {25} euros", "I was charged {25}", "I paid {25}"]),
  orderId: extract.text(["my order number is {A-1043}", "order {A-1043}"]),
  name: extract.text(["my name is {Anna de Vries}", "kind regards, {Anna}"]),
  // The same question about two subjects.
  loginSolved: noul(examples, { clues: ["login", "log in", "password"] }),
  exportSolved: noul(examples, { clues: ["export"] }),
});

const refund = intent.like(["I want a refund", "give me my money back"]);
const router = sortline({
  routes: [
    { name: "refund-review", when: and(refund, field("amount").gte(500)), priority: 1 },
    { name: "refund", when: and(refund, field("orderId").isNotNull()) },
    { name: "ask-order-number", when: and(refund, field("orderId").isNull()) },
  ],
  fallback: { name: "human" },
});

const emails = [
  `Hello,

On 12/05/2026 I was charged €1,250.00 for order B-2291, but I returned the sofa.
I want a refund please.

Kind regards,
Marieke van Dam`,
  "Hi, my name is Tom Baker. I paid forty euros for order C-17. Give me my money back!",
  "I want a refund",
  "The login works again, thanks. The export still does not work.",
];

for (const text of emails) {
  const values = Object.fromEntries(
    Object.entries(read.classify(text)).map(([name, { value }]) => [name, value]),
  );
  console.log(`\n${text.replace(/^/gm, "> ")}`);
  console.log({ route: router.route({ text, ...values }).route, ...values });
}
