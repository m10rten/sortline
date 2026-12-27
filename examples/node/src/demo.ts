import { act } from "./actions.ts";
import { router, type Ticket } from "./router.ts";

const tickets: Ticket[] = [
  // Close to the examples in router.ts.
  { from: "ann", plan: "free", amount: 20, text: "I want a refund" },
  { from: "bob", plan: "free", amount: 900, text: "I want a refund" },
  // In people's own words, with typos.
  { from: "cas", plan: "pro", amount: 20, text: "this is rubbish, i want my cash back" },
  { from: "dee", plan: "free", text: "Website not seem working" },
  { from: "eli", plan: "enterprise", text: "the site does not seem to be working" },
  { from: "fay", plan: "pro", text: "ur app crashed on me again" },
  { from: "gus", plan: "free", text: "pls cancell order" },
  { from: "hal", plan: "pro", text: "wheres my pakage" },
  { from: "ivy", plan: "free", text: "can we upgrade to the bigger plan" },
  { from: "jon", plan: "free", text: "the page about pricing is nice" },
  // Looks like an intent, but is not.
  { from: "kim", plan: "free", text: "I do not want a refund" },
  { from: "lou", plan: "free", text: "I am not working tomorrow" },
  // Shares too few words with the examples, so a person reads it.
  { from: "max", plan: "free", text: "any idea when it gets here?" },
];

console.table(
  tickets.map((ticket) => {
    const decision = router.route(ticket);
    return {
      text: ticket.text,
      plan: ticket.plan,
      amount: ticket.amount ?? "",
      route: decision.route,
      confidence: decision.confidence.toFixed(2),
      action: act(ticket, decision),
    };
  }),
);

const [, , unsure] = tickets;
console.log(`\nWhy "${unsure!.text}" was not refunded automatically:`);
// Candidates are sorted, best first.
for (const { route, matched, confidence, evidence } of router.route(unsure!).candidates.slice(0, 2)) {
  console.log(`  ${matched ? "yes" : "no "} ${route} ${confidence.toFixed(2)}`);
  for (const { condition, matched, confidence, terms } of evidence) {
    console.log(`        ${matched ? "yes" : "no "} ${condition} ${confidence.toFixed(2)} ${terms.join(", ")}`);
  }
}
