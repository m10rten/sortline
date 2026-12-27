import type { Decision, Ticket } from "./router.ts";

// One action per route. A route without an action, or a typo in a name, does not compile.
const actions: Record<Decision["route"], (ticket: Ticket) => string> = {
  incident: ({ from }) => `Opened an incident for ${from}`,
  "incident.urgent": ({ from }) => `Paged the engineer on call for ${from}`,
  "refund-auto": ({ from, amount }) => `Refunded ${amount} euro to ${from}`,
  "refund-review": ({ from }) => `Asked finance to review the refund of ${from}`,
  cancel: ({ from }) => `Cancelled the order of ${from}`,
  tracking: ({ from }) => `Sent the tracking link to ${from}`,
  sales: ({ from }) => `Asked sales to contact ${from}`,
  feedback: ({ from }) => `Thanked ${from} for the feedback`,
  human: ({ from }) => `Put the ticket of ${from} in the queue for a person`,
};

export function act(ticket: Ticket, { route }: Decision): string {
  return actions[route](ticket);
}
