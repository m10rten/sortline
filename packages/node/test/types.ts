// What the types promise. The compiler checks this file; it never runs.
import {
  and,
  choice,
  classifier,
  extract,
  field,
  intent,
  noul,
  not,
  or,
  sortline,
  type Answer,
  type Part,
  type Subject,
  type Candidate,
  type Condition,
  type Decision,
  type Extracted,
  type Route,
  type RouteName,
  type Router,
} from "sortline";

type Equal<A, B> =
  (<T>() => T extends A ? 1 : 2) extends <T>() => T extends B ? 1 : 2 ? true : false;
const expect = <_ extends true>() => {};

const refund = intent.like(["I want a refund"], { unlike: ["refund policy"], threshold: 0.7 });

// Route names: every level of the tree, plus the fallback.
const router = sortline({
  routes: [
    {
      name: "error",
      routes: [
        { name: "user", when: intent.like("wrong password") },
        { name: "system", routes: [{ name: "disk", when: intent.like("disk full") }] },
      ],
    },
    { name: "refund", when: and(refund, field("plan").eq("pro")), threshold: 0.8, priority: 1 },
  ],
  fallback: { name: "human" },
});
type Names = "error" | "error.user" | "error.system" | "error.system.disk" | "refund";
expect<Equal<typeof router, Router<Names, "human">>>();

const decision = router.route("hi");
expect<Equal<typeof decision, Decision<Names, "human">>>();
expect<Equal<typeof decision.route, Names | "human">>();
expect<Equal<typeof decision.candidates, readonly Candidate<Names>[]>>();
if (decision.matched) {
  expect<Equal<typeof decision.route, Names>>();
} else {
  expect<Equal<typeof decision.route, "human">>();
  expect<Equal<typeof decision.confidence, 0>>();
}
const dispatched = router.dispatch({ text: "hi", plan: "pro" });
expect<Equal<typeof dispatched, Promise<Decision<Names, "human">>>>();

// Without a fallback, an unmatched route is null.
const bare = sortline({ routes: [{ name: "refund", when: refund }] }).route("hi");
expect<Equal<typeof bare.route, "refund" | null>>();

// One helper can take the decisions of any router.
const log = (_: Decision) => {};
log(decision);
log(bare);

// Routes from a variable keep their names with `as const`. Without it they are just strings.
const stored = [{ name: "refund", when: refund }] as const;
const fromStored = sortline({ routes: stored }).route("hi");
expect<Equal<typeof fromStored.route, "refund" | null>>();
expect<Equal<RouteName<(typeof stored)[number]>, "refund">>();
const loaded: Route[] = [];
const fromLoaded = sortline({ routes: loaded }).route("hi");
expect<Equal<typeof fromLoaded.route, string | null>>();

// Handlers get the text as a string and other fields as unknown. They may return anything.
sortline({
  routes: [
    {
      name: "refund",
      when: refund,
      handle: async ({ input, decision }) => {
        expect<Equal<typeof input.text, string>>();
        expect<Equal<typeof input.plan, unknown>>();
        expect<Equal<typeof decision, Decision>>();
        return 1;
      },
    },
  ],
});

// An input can be of the app's own type.
interface Message {
  text: string;
  from: { id: number };
}
declare const message: Message;
router.route(message);

// Answers have the labels of their question, alone and in a classifier.
const team = choice({ billing: ["wrong charge"], shipping: "where is my parcel" });
const isRefund = noul({ yes: ["I want a refund"], no: ["a replacement is fine"] });
const triage = classifier({ team, isRefund });
const answers = triage.classify(message);
expect<Equal<typeof answers.team, Answer<"billing" | "shipping" | undefined>>>();
expect<Equal<typeof answers.isRefund, Answer<boolean | undefined>>>();
const alone = team.classify("hi");
expect<Equal<typeof alone, typeof answers.team>>();
const [part] = team.split(message);
expect<Equal<typeof part, Part<"billing" | "shipping" | undefined>>>();
const values = classifier({
  isRefund: noul({ yes: "I want a refund", no: "no refund" }, { clues: ["lamp"] }),
  amount: extract.number(["I paid {25}"]),
  order: extract.text("order {A-1}", { threshold: 0.8 }),
  issues: extract.subjects("{checkout} is failing", { unlike: "{it} works again" }),
}).classify(message);
expect<Equal<typeof values.isRefund, Answer<boolean | undefined>>>();
expect<Equal<typeof values.amount, Extracted<number>>>();
expect<Equal<typeof values.amount.value, number | undefined>>();
expect<Equal<typeof values.order, Extracted<string>>>();
expect<Equal<typeof values.issues.value, readonly Subject[]>>();
const fromFile: Record<string, string[]> = {};
const open = choice(fromFile).classify("hi");
expect<Equal<typeof open.value, string | undefined>>();

// Every operator gives a condition.
const conditions = [
  field("a").eq(new Date()),
  field("a").ne(true, { caseSensitive: true }),
  field("a").between(1, 2),
  field("a").between(new Date(), new Date()),
  field("a").in(["x", 1, true]),
  field("a").matches(/x/),
  field("a").isNull(),
  or(refund, not(refund)),
];
expect<Equal<typeof conditions, Condition[]>>();

// Mistakes that must not compile.
// @ts-expect-error no such route
decision.route === "refnud";
// @ts-expect-error a subroute goes by its full name
decision.route === "user";
// @ts-expect-error a decision is read-only
decision.confidence = 1;
// @ts-expect-error an input needs a text
router.route({ message: "hi" });
// @ts-expect-error a text is a string
router.route({ text: 5 });
// @ts-expect-error a router needs routes
sortline({ fallback: { name: "human" } });
// @ts-expect-error a route needs a name
sortline({ routes: [{ when: refund }] });
// @ts-expect-error a field on its own is not a condition
sortline({ routes: [{ name: "a", when: field("a") }] });
// @ts-expect-error a condition only comes from this package
sortline({ routes: [{ name: "a", when: {} }] });
// @ts-expect-error a threshold is a number
sortline({ routes: [{ name: "a", when: refund, threshold: "0.8" }] });
// @ts-expect-error no such label
answers.team.value === "biling";
// @ts-expect-error no such question
answers.refund;
// @ts-expect-error a no needs examples
noul({ yes: "I want a refund" });
// @ts-expect-error a classifier groups questions, not examples
classifier({ team: { billing: "wrong charge" } });
// @ts-expect-error a value needs examples
extract.number();
// @ts-expect-error nothing to combine
and();
// @ts-expect-error a bound is a number or a date
field("a").gt("5");
// @ts-expect-error both bounds are of one kind
field("a").between(1, new Date());
// @ts-expect-error an object can not be compared
field("a").eq({});
// @ts-expect-error a pattern is a RegExp
field("a").matches("x");
// @ts-expect-error examples are strings
intent.like([1]);
