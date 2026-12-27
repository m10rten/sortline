# Sortline SDK

Status: the engine is a Rust crate in [crates/sortline](crates/sortline), the Node SDK is in [packages/node](packages/node). Both cover everything in this document. Neither is released yet.

Sortline is an intent classifier. You describe each intent with a few example phrases. Sortline learns from them when the router is created, then tells you which intent a message expresses, how confident it is, and which words decided it. It runs in process and uses no LLM, embeddings, model downloads or network calls.

Around the classifier sits a small rule layer. It combines intents with conditions on other data, such as the channel or the customer's plan, and routes the message to a name or handler.

This document defines the engine's behaviour and the public Node interface. Build order: the engine, then the Node SDK, then SDKs for other languages.

## Quick look

Classify a message:

```ts
import { sortline, intent } from "sortline";

const router = sortline({
  routes: [
    { name: "greeting", when: intent.like(["user says hello", "good morning"]) },
    { name: "refund", when: intent.like(["I want a refund", "give me my money back"]) },
    { name: "cancel", when: intent.like(["cancel my order", "stop the delivery"]) },
  ],
  fallback: { name: "human" },
});

const { route, confidence } = router.route("can i get my money back please");
// "refund", for example 0.82
```

Add rules and handlers where you need them:

```ts
import { sortline, intent, field, and, or } from "sortline";

const router = sortline({
  routes: [
    {
      name: "greeting",
      when: intent.like(["user says hello", "hi there", "good morning"]),
      handle: async ({ input }) => reply(input, "Hello!"),
    },
    {
      name: "refund",
      when: and(
        field("channel").eq("email"),
        or(
          intent.like(["I want a refund", "give me my money back"]),
          field("subject").contains("refund"),
        ),
      ),
    },
  ],
  fallback: { name: "human" },
});

const decision = router.route({
  text: "Can I get my money back please?",
  channel: "email",
  subject: "Order 1042",
});

decision.route; // "refund"
decision.confidence; // for example 0.82
```

Confidence values in this document are illustrative.

## Concepts

| Concept   | Meaning                                                                        |
| --------- | ------------------------------------------------------------------------------ |
| Input     | A `text` plus any other fields. A bare string is short for an input with text only |
| Intent    | A meaning you want to recognise, described by example phrases                  |
| Condition | An immutable expression. Evaluates to `matched` (boolean) and `confidence` (0 to 1) |
| Route     | A `name`, a `when` condition, and optionally a `handle`, a `priority`, a `threshold` and nested `routes` |
| Decision  | The chosen route, its confidence, and how every route scored                   |

A router is immutable and safe to share. Conditions can be stored in constants and reused across routes.

## Subroutes

A route can hold `routes` of its own. The router first picks the route, then picks among its children. This sorts log lines into errors, and errors into kinds:

```ts
const router = sortline({
  routes: [
    {
      name: "error",
      routes: [
        { name: "user", when: intent.like(["invalid email address", "wrong password"]) },
        { name: "system", when: intent.like(["out of memory", "connection refused"]) },
        { name: "application", when: intent.like(["null pointer exception", "failed to parse json"]) },
      ],
    },
    { name: "activity", when: intent.like(["job finished", "server started"]) },
  ],
});

router.route("java.lang.OutOfMemoryError: Java heap space").route; // "error.system"
```

- **Names.** A decision names the full path, joined with dots. Names are unique among siblings and may not contain a dot.
- **A parent without `when`** learns from the `intent.like` examples of all its children, as one intent. If a child has no intent, the parent needs a `when`.
- **A parent with `when`** uses only that condition. If the log level is already known, `when: field("level").eq("error")` is more certain than any classification.
- **Children compete only with their siblings**, in a classifier of their own. Clash detection also works per level: `error.timeout` and `payment.timeout` can both exist.
- **No child matches.** The decision stops at the parent, `"error"`. Its `handle` runs. The router does not go back to try another branch.
- **One handler runs**: that of the deepest matching route. If it has none, its closest parent's runs.
- **Confidence** is the lowest along the path, as with `and`.
- **Depth** is not limited.

Grouping also improves accuracy. On CLINC150, with its 150 intents in 10 groups and 50 examples each, 94% of the routed messages were right and 90% of the unrelated ones were stopped. With all 150 on one level that was 92% and 83%. With 10 examples, a tree is also more often right (88% against 84%) but routes fewer messages (64% against 68%).

## Intents

`intent.like(examples)` defines an intent and matches when the message expresses it.

```ts
intent.like("user wants to cancel an order");

intent.like(["cancel my order", "stop my order"], {
  unlike: ["cancel my meeting"],
  threshold: 0.75,
});
```

| Option      | Meaning                                                               |
| ----------- | --------------------------------------------------------------------- |
| `unlike`    | Phrases that look similar but mean something else. They count against the intent |
| `threshold` | Minimum confidence to match, instead of the route's or router's        |

### How intents work together

The router collects every `intent.like` in its routes and trains one classifier on them at startup.

- **Intents compete.** Words that are typical for one intent count more than words that several share. With "cancel my order" and "track my order" both defined, "cancel" and "track" decide and "order" says little.
- **Intents are scored separately.** Scores do not add up to 1. A message can express two intents, and an unrelated message scores low on all of them and goes to the fallback.
- **Reuse is safe.** Two routes with the same examples share one intent and do not compete. Store it in a constant and combine it with rules that tell the routes apart.
- **Keep paraphrases together.** Put them in one `intent.like([…])`. Spread over `or(intent.like(a), intent.like(b))` they become two intents that compete.

```ts
const refund = intent.like(["I want a refund", "give me my money back"]);

const router = sortline({
  routes: [
    { name: "refund-vip", when: and(refund, field("plan").eq("enterprise")), priority: 1 },
    { name: "refund", when: refund },
  ],
});
```

### Clash detection

Two routes may not claim the same intent unless their details separate them. The router checks this when it is created and throws if they clash.

This throws, because nothing decides between the two routes:

```ts
sortline({
  routes: [
    { name: "welcome", when: intent.like("user says hello") },
    { name: "greeting", when: intent.like("user says hello") },
  ],
});
```

This passes, because no date satisfies both:

```ts
const hello = intent.like("user says hello");
const launch = new Date("2027-01-01");

sortline({
  routes: [
    { name: "pre-launch", when: and(hello, field("date").lt(launch)) },
    { name: "post-launch", when: and(hello, field("date").gte(launch)) },
  ],
});
```

**When intents overlap.** Either is enough:

- They share an example after normalisation. "user says hello" and "user says hi" overlap, because "hello" and "hi" are synonyms.
- At least one in ten examples of one intent also match the other, at that intent's threshold. With ten examples or fewer, one is enough.

**When overlapping intents are allowed:**

| Details                                                       | Result                              |
| ------------------------------------------------------------- | ----------------------------------- |
| None, or the same on both routes                              | Clash                               |
| Cannot both be true: `lt(x)` and `gte(x)`, `eq("a")` and `eq("b")`, `c` and `not(c)` | Allowed      |
| Can both be true: `gt(5)` and `lt(10)`, or a rule on only one route | Clash, unless `priority` differs |
| Cannot be compared: two different `contains`, `like` or `matches` patterns, or different fields | Clash, unless `priority` differs |

Priority does not excuse a route that can never win. If the higher-priority route matches whenever the lower one does, the lower one is unreachable and the router throws. A specific route therefore needs the higher priority, as `refund-vip` has above.

To fix a clash, merge the routes, add a separating rule, set `priority`, or add `unlike` phrases when the intents only look alike. The error lists every clash at once, with both route names and the example or rule that causes it:

```text
Routes "welcome" and "greeting" clash: both match "user says hello" and no rule separates them.
```

What it does not cover:

- **A few lookalikes among many examples.** With 50 examples, up to four may also match another intent without an error.
- **Unseen messages.** The check uses your examples. "Hello, I want a refund" can still match two separate intents. Confidence decides, and `candidates` shows both.
- **Gaps.** In the date example, a message without a date matches neither route and goes to the fallback.
- **Rules without an intent.** Routes with only field checks may overlap. Priority and order decide.

### Language knowledge

Sortline ships with knowledge of English, so a few examples go further than their literal words. These are the cases v1 must handle:

| Knowledge    | Example phrase    | Message                       | Result                                      |
| ------------ | ----------------- | ----------------------------- | ------------------------------------------- |
| Descriptions | `user says hello` | "Hello there"                 | Match: "user says" is read as a description |
| Synonyms     | `user says hello` | "Hi"                          | Match: common conversational synonyms are built in |
| Related words | `cancel my order` | "scrap the order pls"        | Match: counts for less than the word itself |
| Word forms   | `cancel my order` | "cancelling both orders"      | Match                                       |
| Typos        | `cancel my order` | "I'd like to cancle my ordr"  | Match                                       |
| Negation     | `I want a refund` | "I do not want a refund"      | No match: "refund" is read as negated       |

`noul` and `extract.subjects` also know [common words for works and fails](#whether-something-works).

Related words come from a built-in list of more than 200 groups of everyday English, such as "cancel, scrap, call off". There is nothing to train or download. Sortline uses the list only for words that your examples lack, so your examples always win. It counts in full up to five examples per intent and fades out with more, because a word that many examples lack is more likely to mean something else.

Limits:

- It does not infer meaning beyond its word knowledge. "This thing is useless, I'm done with you" does not match `cancel my subscription` unless an example resembles it.
- Negation covers direct forms such as "not", "don't" and "without". It ends at punctuation, a dash or a question word, so "I don't know how to cancel" is about cancelling. A "no" straight before "I", "we" or "please" is an answer, so "No I want to cancel" is too. Sarcasm and hypotheticals are not understood.
- A shared noun can mislead when there are few examples. "Nothing wrong with the printer anymore" can match an intent about broken printers.
- Domain terms need examples or your own synonyms:

```ts
sortline({
  synonyms: [["subscription", "plan", "membership"]],
  routes,
});
```

Start with five to ten short examples per intent, in the words your users type. Add misrouted messages as new examples: more examples improve accuracy more than any setting. With three examples per intent, loosely worded messages often have the right intent on top but stay below the threshold. A threshold of 0.4 routes more of them, with more mistakes. See [measured accuracy](#measured-accuracy).

### Other domains and log lines

The engine has no subject of its own, and there is no mode to choose. The examples define the domain. Names from code, numbers and ids are handled in every text:

| Knowledge       | Example phrase             | Message                                | Result |
| --------------- | -------------------------- | -------------------------------------- | ------ |
| Names from code | `null pointer exception`   | "java.lang.NullPointerException"       | Match: the name is split into words |
| Short numbers   | `"GET / HTTP/1.1" 404`     | a line with status 500                 | 404 and 500 are different evidence |
| Ids and dates   | `connection refused`       | "2026-11-02T08:20:11Z connection refused 10.0.4.17:6379" | Match: timestamps, addresses, hashes and numbers of six or more digits are ignored |
| Inability       | `failed to connect`        | "could not connect", "nobody can connect" | Match: it is read as a failure, not a negation |
| Hedged failure  | `the page does not work`   | "the page does not seem to be working"    | Match: words such as "seem" and "really" may stand between "not" and the verb |
| Technical terms | `connection timed out`     | "ETIMEDOUT", "timeout"                 | Same term. Also "db", "config", "auth" and similar |

For logs:

- Use real lines as examples when the wording is fixed. Two per event are enough to recognise it again.
- Classify the message, not the whole line, when your logger can give you both.
- Use `field` rules for what is already structured, such as level, service or status code.

## Router

| Option      | Default  | Meaning                                                   |
| ----------- | -------- | --------------------------------------------------------- |
| `routes`    | required | Ordered list, at least one                                |
| `fallback`  | none     | A `name` and optional `handle`, used when nothing matches |
| `threshold` | `0.5`    | Minimum score for `intent.like` to match                  |
| `synonyms`  | none     | Your own groups of equal words or phrases, added to the built-in ones |

Routes are a list rather than a map keyed by name, because order is the final tie-breaker.

| Node                     | Behaviour                                              |
| ------------------------ | ------------------------------------------------------ |
| `router.route(input)`    | Synchronous and pure. Returns a decision, runs nothing |
| `router.dispatch(input)` | Routes, awaits the handler, returns the same decision  |

### Names or handlers

`handle` is optional. Leave it out to act on the name yourself:

```ts
const { route } = router.route(message);

switch (route) {
  case "greeting": return greet();
  case "refund":   return openRefund();
  case "human":    return escalate();
}
```

In TypeScript, `route` is a union of the declared names, so a typo is a compile error. If you store `routes` in a variable first, add `as const` to keep the names.

With `dispatch`:

- The handler receives the input and the decision.
- A route without a handler runs nothing and still returns its decision.
- The handler's return value is ignored. Use `route` when you need to return something.
- Handler exceptions propagate unchanged.

## Rules

Rules narrow an intent or route on data alone.

### Combinators

| Node           | Matches when          |
| -------------- | --------------------- |
| `and(a, b, …)` | Every condition matches |
| `or(a, b, …)`  | At least one matches  |
| `not(a)`       | `a` does not match    |

They nest to any depth: `and(c1, or(c2, not(c3)))`.

### Fields

`field(path)` reads one value from the input. Dots walk nested objects: `field("customer.plan")`. `field("text")` reads the text itself.

| Node                      | SQL                       | Applies to            |
| ------------------------- | ------------------------- | --------------------- |
| `.eq(v)` / `.ne(v)`       | `=` / `<>`                | string, number, boolean, date |
| `.gt(v)` / `.gte(v)`      | `>` / `>=`                | number, date          |
| `.lt(v)` / `.lte(v)`      | `<` / `<=`                | number, date          |
| `.between(a, b)`          | `BETWEEN`, inclusive      | number, date          |
| `.in([…])` / `.notIn([…])` | `IN` / `NOT IN`          | string, number, boolean, date |
| `.like(pattern)`          | `LIKE` with `%` and `_`   | string                |
| `.contains(v)`            | `LIKE '%v%'`              | string, list          |
| `.startsWith(v)`          | `LIKE 'v%'`               | string                |
| `.endsWith(v)`            | `LIKE '%v'`               | string                |
| `.matches(regex)`         | `REGEXP`                  | string                |
| `.isNull()` / `.isNotNull()` | `IS NULL` / `IS NOT NULL` | any             |

Rules:

- **Case.** String operators ignore case. Pass `{ caseSensitive: true }` to change that. `matches` follows the regex's own flags.
- **Types.** No coercion: the string `"100"` does not equal the number `100`. A type mismatch is not a match and never throws.
- **Numbers.** Compared as 64-bit floats.
- **Missing values.** A missing field counts as null. Unlike SQL there is no `UNKNOWN`: `ne` and `notIn` are exact negations of `eq` and `in`, so they match a missing field.
- **Lists.** `contains` on a list tests for an equal element. On a string it tests for a substring, so `contains("art")` matches "party".
- **LIKE.** `field().like` is a SQL wildcard pattern. It is unrelated to `intent.like`, which classifies. Use a backslash to match a literal `%` or `_`.
- **Regex.** A native `RegExp`. A backtracking pattern can hang on hostile text and Node has no timeout for it, so keep patterns simple.

## Confidence

Confidence is a match score from 0 to 1. It is not a probability: 0.8 does not mean "right 80% of the time". Use it to rank routes and to set thresholds you have tested on your own messages.

Each condition produces `matched` and `confidence` separately:

| Condition     | Matched                          | Confidence                                                             |
| ------------- | -------------------------------- | ---------------------------------------------------------------------- |
| `field(…)`    | The operator's result            | 1 if matched, otherwise 0                                              |
| `intent.like` | Score is at or above the threshold | The score                                                            |
| `and`         | All match                        | Lowest of its conditions. If unmatched, lowest of the unmatched ones   |
| `or`          | Any matches                      | Highest of the matched ones. If none matched, highest of all           |
| `not`         | Inner does not match             | 1 minus the inner confidence                                           |

A chain is as strong as its weakest link, and alternatives are as strong as their best option. Combining an intent with a field check through `and` leaves a matching route's confidence unchanged. Example:

```text
and                                          matched, 0.82
├─ field("channel").eq("email")              matched, 1
└─ or                                        matched, 0.82
   ├─ intent.like("give me my money back")   matched, 0.82
   └─ field("subject").contains("refund")    not matched, 0
```

### Choosing a route by confidence

`threshold` sets the confidence from which an intent matches. The most specific one counts:

| Set on                               | Applies to                                           |
| ------------------------------------ | ---------------------------------------------------- |
| `intent.like(…, { threshold: 0.8 })` | That intent                                          |
| A route: `threshold: 0.8`            | The intents in its `when`, or those it learns from its subroutes. Not the subroutes themselves |
| The router: `threshold: 0.8`         | Everything else. The default is 0.5                  |

A score equal to the threshold matches. Field checks are always 1 or 0, so a threshold does not affect them.

To act on a sure message and double-check a less sure one, give two routes the same intent. The stricter route needs the higher priority:

```ts
const refund = intent.like(["I want a refund", "give me my money back"]);

sortline({
  routes: [
    { name: "refund", when: refund, threshold: 0.8, priority: 1 },
    { name: "confirm-refund", when: refund }, // from 0.5 up to 0.8
  ],
  fallback: { name: "human" }, // below 0.5
});
```

### Choosing the winner

Among the matched routes:

1. Highest `priority` (default 0)
2. Highest confidence
3. First declared

A route with only field checks has confidence 1, so it beats any less certain intent route. Set `priority` when that is wrong.

### The decision

```jsonc
{
  "matched": true,
  "route": "refund",
  "confidence": 0.82,
  "candidates": [
    {
      "route": "refund",
      "matched": true,
      "confidence": 0.82,
      "evidence": [
        { "condition": "field(\"channel\").eq(\"email\")", "matched": true, "confidence": 1, "terms": [] },
        { "condition": "intent.like(\"I want a refund\", \"give me my money back\")", "matched": true, "confidence": 0.82, "terms": ["money back", "my"] },
        { "condition": "field(\"subject\").contains(\"refund\")", "matched": false, "confidence": 0, "terms": [] }
      ]
    },
    { "route": "greeting", "matched": false, "confidence": 0.1, "evidence": [/* … */] }
  ]
}
```

- `candidates` holds the routes of every level the router looked at, by full path, level by level from the top. Within a level the matched ones come first, in winning order, then the rest by confidence. Use it to spot a close runner-up or a near miss.
- `evidence` lists the field and intent checks in declaration order. `condition` is for logs; do not parse it.
- `terms` lists the message's words and fixed phrases that counted most towards an intent, strongest first. Use it to see why a message was misrouted.
- When nothing matches, `matched` is false, `confidence` is 0, and `route` is the fallback name, or null without a fallback.

## Classifier

A router gives one answer: where a message goes. A question tells you one fact about a message, and leaves the action to you. It works on its own:

```ts
import { noul } from "sortline";

const needsInfo = noul({
  yes: ["what do you need from me", "which details are missing"],
  no: ["here is my order number", "I have attached the invoice"],
});

needsInfo.classify("which details do you need").value; // true
```

To ask several questions about the same message, group them in a classifier:

```ts
import { classifier, choice, noul } from "sortline";

const triage = classifier({
  team: choice({
    billing: ["wrong charge on my invoice", "payment problem"],
    shipping: ["where is my parcel", "the box was empty"],
    tech: ["the product does not work", "I get an error"],
  }),
  refund: noul({
    yes: ["I want a refund", "give me my money back"],
    no: ["I do not want a refund", "a replacement is fine"],
  }),
});

const { team, refund } = triage.classify("The box arrived empty and I want my money back");

team.value;        // "shipping"
team.confidence;   // 0.63
refund.value;      // true
refund.confidence; // 0.72
```

| Question            | Use                         | `value`                          | When nothing is clear |
| ------------------- | --------------------------- | -------------------------------- | --------------------- |
| `choice(labels)`    | One label out of several    | The label with the highest score | `undefined`           |
| `noul({ yes, no })` | A yes or a no               | `true` or `false`                | `undefined`, also when the message says both |

`choice` and `noul` are named after the question types of [Jev](https://typesafe.ai/blog/introducing-system-one-models-and-jev), a hosted model for typed decisions. They work differently here: Jev reads an instruction and returns a probability, Sortline learns from examples and returns a match score.

- **Labels need examples.** They are learned like the examples of `intent.like`, with the same [language knowledge](#language-knowledge). The name of a label or question means nothing to the engine, so a question cannot be asked in words, such as "Is the customer angry?".
- **Unclear is an answer.** A label counts when its score reaches the threshold. "hello" scores 0 on every label above, so both values are `undefined`. Handle that case, for example by asking a person.
- **A no needs evidence.** `noul` requires examples for both sides. A message that does not mention a refund is not a "no".
- **Questions are independent.** Each one learns only from its own examples. Adding a question never changes the answers to another.
- **Confidence** is the score of the chosen label, and 0 when there is none. It is a match score, not a probability, see [Confidence](#confidence).
- **Scores** has every label with its score and deciding words, highest first. Use it to see how close the others were.
- **Labels must differ.** Labels of one question that share examples [clash](#clash-detection), and creating the question throws.

`threshold` and `synonyms` work as on a router, and are set per question:

```ts
const topic = choice(
  { damage: ["it arrived broken"], delay: ["still waiting for my parcel"] },
  { threshold: 0.4, synonyms: [["parcel", "shipment"]] },
);
```

A question learns when it is created, so a mistake in it fails at startup. `classifier` only groups questions: it learns nothing itself, has no options, and gives the same answers as the questions do alone.

### Emails, and messages about several things

A whole email can go into `classify`. The engine scores neighbouring sentences together and keeps the best score per label, so a greeting or a signature does not hide the answer. Text quoted from an earlier message is left out.

A message can solve one problem and not another. `noul` is then unclear: a message that says both yes and no gets `undefined`. To get an answer per subject, `split` the message with a `choice` and ask about each part:

```ts
const topic = choice({
  login: ["I can not log in", "the login page"],
  export: ["the export of my report", "the exported file is empty"],
});
const solved = noul({
  yes: ["it works again", "the problem is solved"],
  no: ["it still does not work", "that did not help"],
});

const email = "The login works again, thanks. The export still does not work.";

solved.classify(email).value; // undefined

for (const part of topic.split(email)) {
  console.log(part.value, solved.classify(part.text).value);
}
// login true
// export false
```

- **A part** has the `text` as written, plus the answer that `classify` gives for that text.
- **A new part starts** at a sentence that fits another label, or inside a sentence at a word such as "but" or "however".
- **A sentence without a label** belongs to the part before it. In front of the first label it is a part of its own, with the value `undefined`, such as a greeting. "It works again! Now about the export" does not count as a solved export.
- **A label can come back.** An email that returns to its first subject gives two parts with that label.

### What a question is about

When you know the subjects, name them with `clues`. The question then only reads what a message says about them:

```ts
const examples = {
  yes: ["it works again", "the problem is solved"],
  no: ["it still does not work", "that did not help"],
};

const status = classifier({
  login: noul(examples, { clues: ["login", "log in", "password"] }),
  export: noul(examples, { clues: ["export"] }),
});

const { login, export: exported } = status.classify("The login works again, thanks. The export still does not work.");

login.value;    // true
exported.value; // false
```

- **Clues are optional**, on `choice` and `noul`. A clue is a word or a phrase. Of a phrase, all words must be in the sentence, in any order. Other word forms and synonyms count.
- **It reads the sentences with a clue.** When these fit no label, it also reads the sentence after each: "I looked at the invoice. It is solved now." It skips that sentence when it starts with another subject, as in "I looked at the invoice. The printer works again."
- **Without a clue in the message** the value is `undefined`, however clear the rest is.
- **Clues or `split`?** Use clues for subjects you ask about by name. Use `split` to find out which subjects a message has.

### Whether something works

A `noul` often asks whether something works, is solved or still fails. When the examples of one side say that it works and those of the other side that it fails, the engine adds common words for both, such as "resolved", "running" and "restored" against "crashes", "declined" and "stuck":

```ts
const solved = noul({
  yes: ["it works again", "the problem is solved", "that fixed it"],
  no: ["it still does not work", "the problem is back", "that did not help"],
});

solved.classify("the backup was restored").value;          // true
solved.classify("my payments are declined").value;  // false
```

- **Only then.** Other questions, such as "does it ask for a refund?", get no extra words. Neither do `choice` and routers.
- **Your examples come first.** The words add to them and do not count as examples of yours.
- **"Could not" is about the past**, so it does not tell that it fails now: "I could not log in last week. That fixed it." is solved. "Can not" does count as a failure.
- **More answers, and some wrong ones.** An email that uses such a word for something else can get an answer where it should be unclear: "we look forward to working with you". Set a higher `threshold` when a wrong answer costs more than none.

### Taking values from a message

`extract` takes a number or a piece of text out of a message. Put the value of an example in braces:

```ts
import { classifier, extract } from "sortline";

const values = classifier({
  amount: extract.number(["a refund of {25} euros", "I paid {25}"]),
  orderId: extract.text(["my order number is {A-1043}", "order {A-1043}"]),
  name: extract.text(["my name is {Anna de Vries}"]),
});

const { amount, orderId, name } = values.classify("I paid €1,250 for order B-2291");

amount.value;  // 1250
amount.text;   // "€1,250"
orderId.value; // "B-2291"
name.value;    // undefined
```

An extract also works alone, with `amount.classify(text)`, and next to `choice` and `noul` in one classifier.

- **The words around the value are required.** They are the clues that tell an amount from an order number, so `"{25}"` alone throws. An example without braces, such as `"order number"`, is only a clue: the value is on either side of it.
- **Confidence** is how well the words around the value fit all examples together, on both sides. Close words count most. Unknown words next to the value lower it, and clues in another sentence do not count. Below the threshold the value is `undefined`.
- **It knows places, not kinds.** The engine learns where a value stands, not what it means. When a message has another kind of value in the same place, that is what you get: `"the weather in {Paris}"` also finds "Texas". Check a value against your own list when that matters.
- **`unlike` rules out lookalikes.** It takes messages without the value: `extract.text("the weather in {Paris}", { unlike: "the weather in Texas" })` no longer finds "Texas". Use messages that went wrong. It does not teach what a state is, so "the weather in Ohio" still gives "Ohio". Give at least as many examples as `unlike` messages, or it also finds fewer real values.
- **One value.** The best fit wins, or the first of equals. To get a value per subject, `split` the message first.
- **Numbers** can be written as `1,250.50`, `1.250,50`, `€40`, `25kg`, `5k` or `two hundred and ten`. `1,250` is a thousand and `12,50` is a decimal. Dates such as `12/05/2026`, times and ids such as `A-1043` are not numbers. All currencies count as the same clue, and the value does not tell which one it was. That is in `text`.
- **Text looks like the example.** A value with a digit, such as `{A-1043}`, only finds values with a digit. With a capital, such as `{Anna}`, it only finds names with a capital, so use `{anna}` to accept both. An address with `@` only finds those. With empty braces, `{}`, a value must stand out: a digit, a capital inside the sentence, or quotation marks.
- **Length.** A name goes on while its words have capitals, as in "Jan van der Berg". Other text has at most as many words as the example.

To route on a value, pass it as a field:

```ts
const router = sortline({
  routes: [
    { name: "refund-review", when: and(refund, field("amount").gte(500)), priority: 1 },
    { name: "refund", when: and(refund, field("orderId").isNotNull()) },
  ],
  fallback: { name: "ask" },
});

const { amount, orderId } = values.classify(text);
router.route({ text, amount: amount.value, orderId: orderId.value });
```

**When a value is missing.** Every value is optional: `value` and `text` are `undefined` when the message does not have it, and the type says so. Give a default with `??`, or ask for it:

```ts
const quantity = values.classify(text).amount.value ?? 1;

if (orderId.value === undefined) askForOrderNumber();
```

In a router, `field("orderId").isNull()` matches a missing value.

### Finding issues you did not list

`extract.subjects` finds everything a message says the same about, such as all that is broken. You give examples of how a problem sounds, not of what can break:

```ts
import { choice, extract } from "sortline";

const issues = extract.subjects(
  [
    "{checkout} is failing",
    "{the site} times out",
    "I can not open {the dashboard}",
    "{the total} is wrong",
    "{the parcel} never arrived",
    "{the report} is slow",
  ],
  { unlike: ["{it} works again", "{the problem} is solved"] },
);

issues.classify("checkout failing and site timeout").value;
// [
//   { name: "checkout", text: "checkout failing", confidence: ... },
//   { name: "site", text: "site timeout", confidence: ... },
// ]
```

To see which of them you know, ask a `choice` about each `text`. What fits no label is new to you, and still has a name:

```ts
const topic = choice({
  billing: ["my invoice is wrong", "I was charged twice"],
  shipping: ["my parcel never arrived", "the delivery is late"],
});

for (const issue of issues.classify("My parcel never arrived and the checkout is failing").value) {
  console.log(`${topic.classify(issue.text).value ?? "unknown"} - ${issue.name}`);
}
// shipping - parcel
// unknown - checkout
```

- **`value` is a list**, in the order of the message, and empty when there is nothing. Each name is in it once. It works inside a `classifier` too.
- **The subject is not learned.** Only the words around the braces are. When most examples say that something fails, the engine adds [common words for that](#whether-something-works). Still give 10 to 20 ways to say it, because an issue in words that nothing covers is missed: "the invoice lists a seat we removed".
- **A "not" counts** when an example has one: with "never arrived", "the scanner won't pair" is an issue as well. "I did not change it" is about a person, so it is not.
- **`unlike`** takes phrases that look similar but are fine, such as "works again".
- **Several in one sentence** are cut at commas, "and", "also" and "but". "Checkout, search and login are failing" gives three.
- **It is not only for issues.** Examples such as "I love {the new design}" find what people like.
- **Names are as written**, so "site" and "website" are two names. Group them with a `choice` or in your own code.

Expect misses: see [Measured accuracy](#measured-accuracy).

### With a router

Use a router when each message goes to one place. Use questions when you need facts, to store, filter or decide with. To route on the answers, pass them as fields:

```ts
const router = sortline({
  routes: [
    { name: "refund-shipping", when: and(field("refund").eq(true), field("team").eq("shipping")), priority: 1 },
    { name: "shipping", when: field("team").eq("shipping") },
  ],
  fallback: { name: "human" },
});

const { team, refund } = triage.classify(text);
router.route({ text, team: team.value, refund: refund.value });
```

An `undefined` value counts as a missing field, so `eq` does not match it.

### Types

```ts
export function classifier<const Q extends Questions>(
  questions: Q,
): Classifier<Q>;

export function choice<const L extends string>(
  labels: Readonly<Record<L, Examples>>,
  options?: QuestionOptions,
): Question<L | undefined>;

export function noul(
  examples: { readonly yes: Examples; readonly no: Examples },
  options?: QuestionOptions,
): Question<boolean | undefined>;

export type Examples = string | readonly string[];
export type Questions = Readonly<
  Record<string, Question<unknown> | Extractor<unknown> | Subjects>
>;

export interface QuestionOptions {
  readonly threshold?: number;
  readonly clues?: Examples;
  readonly synonyms?: readonly (readonly string[])[];
}

export const extract: {
  number(examples: Examples, options?: ExtractOptions): Extractor<number>;
  text(examples: Examples, options?: ExtractOptions): Extractor<string>;
  subjects(examples: Examples, options?: SubjectsOptions): Subjects;
};

export interface SubjectsOptions extends ExtractOptions {
  /** Phrases that look similar but are none. */
  readonly unlike?: Examples;
}

export interface Subjects {
  classify(input: string | RouteInput): FoundSubjects;
}

export interface FoundSubjects {
  readonly value: readonly Subject[];
}

export interface Subject {
  readonly name: string;
  readonly text: string;
  readonly confidence: number;
}

export interface ExtractOptions {
  readonly threshold?: number;
  /** Messages without the value. */
  readonly unlike?: Examples;
  readonly synonyms?: readonly (readonly string[])[];
}

export interface Extractor<V> {
  classify(input: string | RouteInput): Extracted<V>;
}

export interface Extracted<V> {
  readonly value: V | undefined;
  /** The value as written. */
  readonly text: string | undefined;
  readonly confidence: number;
}

export interface Question<V> {
  classify(input: string | RouteInput): Answer<V>;
  split(input: string | RouteInput): Part<V>[];
}

export interface Classifier<Q extends Questions> {
  classify(input: string | RouteInput): {
    readonly [K in keyof Q]: ReturnType<Q[K]["classify"]>;
  };
}

export interface Answer<V> {
  readonly value: V;
  readonly confidence: number;
  readonly scores: readonly Score[];
}

export interface Part<V> extends Answer<V> {
  readonly text: string;
}

export interface Score {
  /** For `noul`: "yes" or "no". */
  readonly label: string;
  readonly confidence: number;
  readonly terms: readonly string[];
}
```

### Not included

- A scale, such as calm, annoyed, furious. The levels have an order, but scores for words do not. `choice` with those labels works, without the order.
- A question that returns every label that applies, such as tags. Filter `scores` of a `choice` with a limit of your own. Subjects in sentences of their own also come out of `split`.
- Every value of one kind, such as all amounts in a message, or a value that a regex describes.
- An answer that is always given. The highest score is in `scores` if you want to guess.

## Errors

Configuration is checked when the condition, question or router is created, so a mistake fails at startup. The error is a `SortlineConfigError`. Causes:

- No routes, a route name that is empty or contains a dot, or a duplicate name among siblings (the fallback's name included)
- A route without `when` and without child intents to learn from
- An empty `and` or `or`, or an empty `in` list
- A threshold outside 0 to 1, or a priority that is not finite
- An example with no words left after normalisation, such as "user says"
- Routes that clash or can never win, see [Clash detection](#clash-detection)
- An operand type the operator does not support
- A question without labels, a label without a name or examples, or labels that clash
- A clue without words
- An `extract` example without words next to the value, with more than one value, or with a value that is not a number for `extract.number`
- A classifier without questions

Routing and classifying do not throw on unexpected field values. An input without a `text` string is a mistake in the calling code and throws a `TypeError`.

## Type reference

```ts
export function sortline<
  const R extends readonly Route[],
  const F extends string = never,
>(config: SortlineConfig<R, F>): Router<RouteName<R[number]>, F>;

/** "error" | "error.user" | "error.system" */
export type RouteName<R extends Route> = R extends {
  readonly name: infer N extends string;
  readonly routes: infer C extends readonly Route[];
}
  ? N | `${N}.${RouteName<C[number]>}`
  : R["name"];

export interface SortlineConfig<R extends readonly Route[], F extends string> {
  readonly routes: R;
  readonly fallback?: Fallback<F>;
  readonly threshold?: number;
  readonly synonyms?: readonly (readonly string[])[];
}

export interface Route {
  readonly name: string;
  /** Optional only with `routes`: then the children's examples decide. */
  readonly when?: Condition;
  readonly routes?: readonly Route[];
  readonly priority?: number;
  /** Confidence its intents need, instead of the router's threshold. */
  readonly threshold?: number;
  readonly handle?: Handler;
}

export interface Fallback<F extends string = string> {
  readonly name: F;
  readonly handle?: Handler;
}

export type Handler = (context: DispatchContext) => unknown;

export interface DispatchContext {
  readonly input: RouteInput & Readonly<Record<string, unknown>>;
  readonly decision: Decision;
}

export interface RouteInput {
  readonly text: string;
}

export interface Router<N extends string, F extends string = never> {
  route<I extends RouteInput>(input: string | I): Decision<N, F>;
  dispatch<I extends RouteInput>(input: string | I): Promise<Decision<N, F>>;
}

export type Decision<N extends string = string, F extends string = string> =
  | {
      readonly matched: true;
      readonly route: N;
      readonly confidence: number;
      readonly candidates: readonly Candidate<N>[];
    }
  | {
      readonly matched: false;
      /** Null without a fallback. A plain `Decision` can come from any router. */
      readonly route: [F] extends [never] ? null : string extends F ? string | null : F;
      readonly confidence: 0;
      readonly candidates: readonly Candidate<N>[];
    };

export interface Candidate<N extends string = string> {
  readonly route: N;
  readonly matched: boolean;
  readonly confidence: number;
  readonly evidence: readonly Evidence[];
}

export interface Evidence {
  readonly condition: string;
  readonly matched: boolean;
  readonly confidence: number;
  /** Deciding words. Empty for field checks. */
  readonly terms: readonly string[];
}

declare const conditionBrand: unique symbol;
export interface Condition {
  readonly [conditionBrand]: true;
}

export function and(...conditions: [Condition, ...Condition[]]): Condition;
export function or(...conditions: [Condition, ...Condition[]]): Condition;
export function not(condition: Condition): Condition;

export interface IntentOptions {
  readonly unlike?: readonly string[];
  readonly threshold?: number;
}

export const intent: {
  like(
    examples: string | readonly string[],
    options?: IntentOptions,
  ): Condition;
};

export type Scalar = string | number | boolean | Date;
export interface StringOptions {
  readonly caseSensitive?: boolean;
}

export function field(path: string): Field;

export interface Field {
  eq(value: Scalar, options?: StringOptions): Condition;
  ne(value: Scalar, options?: StringOptions): Condition;
  gt(value: number | Date): Condition;
  gte(value: number | Date): Condition;
  lt(value: number | Date): Condition;
  lte(value: number | Date): Condition;
  between(min: number, max: number): Condition;
  between(min: Date, max: Date): Condition;
  in(values: readonly Scalar[], options?: StringOptions): Condition;
  notIn(values: readonly Scalar[], options?: StringOptions): Condition;
  like(pattern: string, options?: StringOptions): Condition;
  contains(value: Scalar, options?: StringOptions): Condition;
  startsWith(value: string, options?: StringOptions): Condition;
  endsWith(value: string, options?: StringOptions): Condition;
  matches(pattern: RegExp): Condition;
  isNull(): Condition;
  isNotNull(): Condition;
}

export class SortlineConfigError extends Error {}
```

`text` is required so that a misspelled key fails to compile. For rules without text, pass an empty string: every intent then scores 0.

## Technical requirements

Three principles decide every trade-off, in this order: stable, small, light.

**Native by design**

- The engine is written in Rust, using only the standard library. No dependencies and no `unsafe`.
- It does no file access, network calls or threading, and has no randomness.
- The Node package is written in TypeScript around a native addon, built with [napi-rs](https://napi.rs). It needs no install scripts or downloads. ES modules only, Node 22 or later.
- A bug in the engine surfaces as a JavaScript exception and does not take the process down.
- `matches` runs in the host language, because it takes the host's own regex. The engine receives the outcome.

**Small bundle**

- The addon for macOS on Apple Silicon, English knowledge included, is 997 kB, or 477 kB gzipped. Users download only the one for their platform.
- Language knowledge is plain data, separate from the logic, so another language can be added without growing the default bundle.

**Light on the CPU**

- All heavy work happens once, when the router is created. Routing looks up precomputed weights.
- Routing is synchronous, on one thread, without background work. Memory is fixed after startup and nothing is cached per message.

| Measure                                    | Target       |
| ------------------------------------------ | ------------ |
| Create a router with 100 intents of 10 examples, clash detection included | under 100 ms |
| Route a 20-word message, 99th percentile   | under 0.5 ms |

Measured from JavaScript on an Apple Silicon laptop, with CLINC150 messages and 10 examples per intent:

| Routes on one level | Create the router | Route, median | Route, 99th percentile |
| ------------------- | ----------------- | ------------- | ---------------------- |
| 10                  | 3 ms              | 0.02 ms       | 0.04 ms                |
| 100                 | 56 ms             | 0.14 ms       | 0.44 ms                |
| 150                 | 118 ms            | 0.20 ms       | 0.32 ms                |

Classification itself takes about 0.01 ms. The rest is building `candidates` and handing them to JavaScript, which grows with the number of routes on a level.

## Engine contract

The engine guarantees:

- The same input and configuration always give the same score. Training has no randomness.
- A message equal to an example after normalisation scores 1.
- Training happens once, when the router is created. Routing never changes the model.
- The same configuration produces the same clashes.
- A Sortline release that alters scores or synonyms is a breaking release, because it can move traffic between routes or introduce a clash.

Clash detection must never miss an overlap between rules: when it cannot prove that two rules exclude each other, it reports a clash.

Adding or changing an intent can shift the scores of the others, because they compete. Keep a set of real messages with their expected route and test it after every change.

### How it classifies

1. Normalise: leave out what an email reply quotes (lines that start with `>`, and everything below the header of an earlier message), split into words, split names from code, lower case, expand contractions, drop punctuation, timestamps, addresses and ids.
2. Apply language knowledge: descriptions, word stems, synonyms, related words, negation.
3. Turn each phrase into features: words and neighbouring word pairs. An unknown word one typo away from a known one counts as that word, at half strength. At most two unknown words count against a message, so long lines can still match.
4. Weigh each feature by how few intents use it.
5. Fit one linear model per intent with ridge regression. The solver starts from zero and runs a fixed number of steps, so training is deterministic.
6. Score every pair of neighbouring sentences, and every stretch as long as the longest example, and keep the best score per intent. A long message has loose words for any intent, so it is never scored as a whole.
7. Divide the score by the average score of the intent's own examples, and limit it to 0 to 1.

### Measured accuracy

On the test splits of two public English datasets, which were not used for tuning, at the default threshold of 0.5:

| Dataset                | Examples per intent | Right intent on top | Routed | Right when routed | Unrelated messages stopped |
| ---------------------- | ------------------- | ------------------- | ------ | ----------------- | -------------------------- |
| CLINC150, 150 intents  | 10                  | 71%                 | 68%    | 84%               | 90%                        |
| CLINC150, 150 intents  | 50                  | 86%                 | 87%    | 92%               | 83%                        |
| BANKING77, 77 intents  | 10                  | 68%                 | 68%    | 82%               | not in dataset             |
| BANKING77, 77 intents  | 50                  | 82%                 | 86%    | 89%               | not in dataset             |

"Routed" is the share of messages with an intent that reach the threshold. The rest go to the fallback. A higher threshold trades fewer routed messages for fewer mistakes: at 0.7 and 10 examples, 92% of the routed CLINC150 messages are right, but only 42% are routed.

Measured on an Apple Silicon laptop, native build: about 90 ms to learn 150 intents of 10 examples, and 13 µs per message at the 99th percentile. These messages are short, mostly one sentence. For raw log lines the 99th percentile is 56 µs. A router with a few examples is ready in about 1.3 ms. Finding issues with 30 examples takes 3 ms to learn, 11 µs for a short sentence and 0.6 ms for an email of 1,480 characters.

**Few examples, loose wording.** Ten small routers, such as banking, travel, smart home and application logs, with five intents of three examples each. The messages were written to break them: slang, typos and words that no example has. Tuning used another set. 250 messages have an intent and 70 are unrelated:

| Threshold               | Right | Wrong | To the fallback | Unrelated messages stopped |
| ----------------------- | ----- | ----- | --------------- | -------------------------- |
| 0.5, no related words   | 20    | 7     | 223             | 68 of 70                   |
| 0.5                     | 82    | 10    | 158             | 68 of 70                   |
| 0.4                     | 107   | 19    | 124             | 63 of 70                   |

The right intent is on top for 158 of the 250. The others need an example that resembles them.

**Emails.** 26 emails, of which 7 with a quoted reply, were asked whether a problem is solved (yes, no or unclear), with three examples per side. 24 answers are right. The other 2 are wrong: one solved problem counts as not solved, and one email about a contract counts as solved. Of 13 emails about several subjects, `split` with `noul` gets every subject right in 12. The other one misses an outcome. These emails were written for this project and used while building it, so expect less on other text.

**Values.** [SNIPS](https://github.com/sonos/nlu-benchmark) has requests to a voice assistant with every value marked. Per value, the engine learned 20 examples from the training split and read the validation split, which was not used for tuning. The last column counts messages without the value that got one:

| Value                     | Right | Wrong | Missed | Found when absent |
| ------------------------- | ----- | ----- | ------ | ----------------- |
| Party size                | 98%   | 0%    | 2%     | 4%                |
| Best rating               | 98%   | 2%    | 0%     | 44%               |
| Rating                    | 76%   | 8%    | 16%    | not measured      |
| Restaurant name           | 68%   | 18%   | 14%    | 24%               |
| City of a restaurant      | 64%   | 15%   | 21%    | 52%               |
| Playlist                  | 63%   | 26%   | 11%    | not measured      |
| City of a weather report  | 57%   | 38%   | 5%     | 66%               |
| Movie                     | 54%   | 24%   | 21%    | 19%               |
| Artist                    | 46%   | 13%   | 41%    | 22%               |

A city is often found when absent because the message names a state, a country or a park in the same place.

With 10 `unlike` messages, taken from training messages that went wrong:

| Value                     | Right, without | Right, with | Found when absent, without | Found when absent, with |
| ------------------------- | -------------- | ----------- | -------------------------- | ----------------------- |
| Party size                | 98%            | 98%         | 4%                         | 4%                      |
| Best rating               | 98%            | 100%        | 44%                        | 28%                     |
| Restaurant name           | 68%            | 71%         | 24%                        | 18%                     |
| City of a restaurant      | 64%            | 65%         | 52%                        | 52%                     |
| City of a weather report  | 57%            | 57%         | 66%                        | 63%                     |
| Movie                     | 54%            | 48%         | 19%                        | 4%                      |
| Artist                    | 46%            | 38%         | 22%                        | 3%                      |

It helps when the words around the value differ, and not for a state in the place of a city. For movies and artists it also costs right answers. So does using it with few examples: with 5 examples and 10 `unlike` messages, party size drops from 93% to 79% right.

The next three measurements use messages from a writer who had not seen the engine. They were not used for tuning, and were measured twice: before and after the last change.

**Values in support messages.** Three or four examples per value, 16 messages that have it and 9 that do not:

| Value          | Right | Wrong | Missed | Found when absent |
| -------------- | ----- | ----- | ------ | ----------------- |
| Amount         | 94%   | 0%    | 6%     | 33%               |
| Invoice number | 75%   | 12%   | 12%    | 33%               |
| City           | 62%   | 19%   | 19%    | 56%               |
| Order number   | 62%   | 19%   | 19%    | 33%               |
| Customer name  | 38%   | 6%    | 56%    | 11%               |
| Quantity       | 31%   | 6%    | 62%    | 22%               |

Too few for precise numbers, but enough to tell: test with your own messages, and give more examples for names and free text.

**Clues.** `noul` with `clues` and three examples per side. Of 76 outcomes, 35 were right, 8 were the opposite and 33 were unclear. On 164 questions about a subject without an outcome, it never gave one. Add examples in the words of your own users.

**Unlisted issues.** 89 issues, with 21 examples of how a problem sounds and 9 of what is none. It found 51, 43 of them with exactly the name that the writer gave. Another 16 finds were no issue in the writer's list. Of 20 messages without an issue, 19 gave nothing.

**Log events.** [LogHub](https://github.com/logpai/loghub) has 2,000 lines from each of 16 systems, labelled with their event type. The engine learned two lines per event and had to recognise others with different values. "Unrelated" are lines of events it was not taught. Half the systems were used for tuning:

| Systems                 | Text         | Routed | Right when routed | Unrelated messages stopped |
| ----------------------- | ------------ | ------ | ----------------- | -------------------------- |
| Used for tuning, 8      | Message only | 100%   | 100%              | 86%                        |
| Used for tuning, 8      | Raw line     | 98%    | 100%              | 90%                        |
| Not used for tuning, 8  | Message only | 100%   | 99.7%             | 83%                        |
| Not used for tuning, 8  | Raw line     | 94%    | 87%               | 78%                        |

One change, ignoring addresses and ids, was prompted by errors seen in the second half, so that half is not fully independent.

Repeat the measurement with `cargo run --release --example benchmark -- <train.tsv> <test.tsv> 10`.

## Build order

1. **Engine**, in Rust. Done.
2. **Node SDK**, on top of the engine. Done. The [release workflow](.github/workflows/release.yml) builds it for each platform.
3. **Other SDKs**, such as .NET, on top of the same engine. The crate itself is the Rust SDK.

On npm, `sortline` holds the JavaScript and depends on one optional package per platform, such as `@sortline/node-darwin-arm64`, which holds the addon. npm installs only the one that fits. The platforms are macOS, Linux (glibc and musl) and Windows, each for x64 and arm64.

```text
crates/sortline/   engine, crates.io: sortline
packages/node/     Node SDK, npm: sortline
```

## Not in v1

- SDKs other than Node
- Handler return values from `dispatch`
- `intent.like` on a field other than `text`
- Loading routes from JSON or YAML
- Language knowledge for languages other than English. Until then they match on literal words, typos, and your own synonyms
