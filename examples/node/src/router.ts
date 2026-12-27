import { and, field, intent, not, sortline } from "sortline";

export interface Ticket {
  readonly text: string;
  readonly from: string;
  readonly plan: "free" | "pro" | "enterprise";
  /** Value of the order the ticket is about, if there is one. */
  readonly amount?: number;
}

const refund = intent.like([
  "I want a refund",
  "give me my money back",
  "return my order for a refund",
  "I want my cash back",
]);

// Creating the router checks the routes. Overlapping intents stop the app here, at startup.
export const router = sortline({
  routes: [
    {
      name: "incident",
      when: intent.like([
        "the website is down",
        "I cannot log in",
        "I cannot get into my account",
        "the website does not work",
        "the page will not load",
        "the app keeps crashing",
        "the app crashed",
        "I get an error when I open the page",
      ]),
      // A ticket that fits no subroute stays at "incident".
      routes: [{ name: "urgent", when: field("plan").eq("enterprise") }],
    },
    {
      // Pays out without a person, so it asks for a small amount and a high confidence.
      name: "refund-auto",
      when: and(refund, field("amount").lte(50)),
      threshold: 0.8,
      priority: 1,
    },
    { name: "refund-review", when: refund },
    {
      name: "cancel",
      when: intent.like([
        "cancel my order",
        "stop the delivery",
        "I no longer need the order",
        "I changed my mind about the order",
      ]),
    },
    {
      name: "tracking",
      when: intent.like([
        "where is my package",
        "track my order",
        "when will it arrive",
        "my parcel has not arrived",
        "the package is still not here",
      ]),
    },
    {
      name: "sales",
      when: and(
        intent.like([
          "how much does it cost",
          "what is the price",
          "I want to upgrade my plan",
          "can I get a quote",
        ]),
        not(field("plan").eq("enterprise")),
      ),
    },
    {
      // Praise names the same things as a complaint. With this route, "app" alone is no incident.
      name: "feedback",
      when: intent.like([
        "I love the app",
        "the website looks great",
        "the page is nice",
        "my package looks beautiful",
        "thank you for the good service",
      ]),
    },
  ],
  fallback: { name: "human" },
});

export type Decision = ReturnType<typeof router.route<Ticket>>;
