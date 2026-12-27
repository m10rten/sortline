# sortline

Lightweight language-based intent classification, rule evaluation and conditional routing - without LLMs.

Describe each intent with a few example phrases. Sortline tells you which intent a message expresses, how confident it is, and where the message should go. It runs in your own process: no LLM, embeddings, model downloads or network calls.

> Not released yet. The versions on npm and crates.io are placeholders.

## Example

```ts
import { sortline, intent, field, and } from "sortline";

const router = sortline({
  routes: [
    { name: "greeting", when: intent.like(["user says hello", "good morning"]) },
    { name: "cancel", when: intent.like(["cancel my order", "stop the delivery"]) },
    {
      name: "refund",
      when: and(
        intent.like(["I want a refund", "give me my money back"]),
        field("channel").eq("email"),
      ),
    },
  ],
  fallback: { name: "human" },
});

const { route, confidence } = router.route({
  text: "can i get my money back please",
  channel: "email",
});
// route: "refund"
```

## What it does

- **Classifies text** from a few examples per intent, and tolerates typos, synonyms and related words.
- **Combines intents with rules** on your other data, such as a channel, a plan or a date.
- **Routes in levels**: first `error`, then `error.user` or `error.system`.
- **Answers questions** about a message, such as which team it is for or whether it asks for a refund, with `choice`, `noul` and `classifier`. Asked whether something works, it also knows common words that your examples lack, such as "restored" and "declined".
- **Finds issues you did not list.** `extract.subjects` turns "checkout failing and site timeout" into "checkout" and "site", so you can handle what no route knows yet.
- **Takes values from text**, such as an amount, an order number or a name, by the words around them. Rules can use them, and `unlike` rules out lookalikes.
- **Finds clashes**: intents that overlap are reported when you create the router, not in production.
- **Lets you set the confidence** a route needs. Below it, the message goes to your fallback.
- **Explains itself**: every decision shows how each route scored.

The engine is written in Rust and has no dependencies. The Node package is a native addon with TypeScript types. Built-in language knowledge is English only for now.

## Documentation

- [examples/node](https://github.com/m10rten/sortline/tree/main/examples/node): a complete support desk in TypeScript
- [SDK.md](https://github.com/m10rten/sortline/blob/main/SDK.md): the full interface, behaviour, measured accuracy and speed
- [CONTRIBUTING.md](https://github.com/m10rten/sortline/blob/main/CONTRIBUTING.md): building, testing and releasing
- [CHANGELOG.md](https://github.com/m10rten/sortline/blob/main/CHANGELOG.md): what changed in each version
- [SECURITY.md](https://github.com/m10rten/sortline/blob/main/SECURITY.md): reporting a vulnerability

## License

[Apache-2.0](https://github.com/m10rten/sortline/blob/main/LICENSE)
