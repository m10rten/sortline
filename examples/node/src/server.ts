import { createServer } from "node:http";
import { json } from "node:stream/consumers";
import { act } from "./actions.ts";
import { router, type Ticket } from "./router.ts";

const plans: readonly unknown[] = ["free", "pro", "enterprise"] satisfies Ticket["plan"][];

function isTicket(value: unknown): value is Ticket {
  if (typeof value !== "object" || value === null) return false;
  const { text, from, plan, amount } = value as Record<string, unknown>;
  return (
    typeof text === "string" &&
    typeof from === "string" &&
    plans.includes(plan) &&
    (amount === undefined || (typeof amount === "number" && amount >= 0))
  );
}

const server = createServer(async (request, response) => {
  const reply = (status: number, body: unknown) =>
    response.writeHead(status, { "content-type": "application/json" }).end(JSON.stringify(body));

  if (request.method !== "POST" || request.url !== "/tickets") {
    return reply(404, { error: "Use POST /tickets." });
  }
  const ticket = await json(request).catch(() => undefined);
  if (!isTicket(ticket)) {
    return reply(400, { error: "A ticket needs text, from and plan. Amount is optional." });
  }
  const decision = router.route(ticket);
  reply(200, {
    route: decision.route,
    confidence: decision.confidence,
    action: act(ticket, decision),
  });
});

const port = Number(process.env.PORT ?? 3000);
server.listen(port, "127.0.0.1", () => console.log(`Listening on http://127.0.0.1:${port}`));
