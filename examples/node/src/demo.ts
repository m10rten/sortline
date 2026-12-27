import { act } from "./actions.ts";
import { router, type Ticket } from "./router.ts";

const tickets: Ticket[] = [
  { from: "ann", plan: "free", amount: 20, text: "I want a refund" },
  { from: "bob", plan: "free", amount: 900, text: "I want a refund" },
  { from: "cas", plan: "pro", amount: 20, text: "can i get my money back please" },
  { from: "dee", plan: "free", text: "I'd like to cancle my ordr" },
  { from: "eli", plan: "pro", text: "Where is my package?!" },
  { from: "fay", plan: "pro", text: "your website is down again" },
  { from: "gus", plan: "enterprise", text: "your website is down again" },
  { from: "hal", plan: "free", text: "how much would an upgrade cost?" },
  { from: "ivy", plan: "free", text: "I do not want a refund" },
  { from: "jon", plan: "free", text: "Do you have vacancies?" },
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
