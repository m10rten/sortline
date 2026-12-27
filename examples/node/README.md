# Support desk

A small TypeScript app that reads support tickets, decides where each one goes, and acts on it. It uses `sortline` and Node, nothing else.

| File                             | Contents                                                      |
| -------------------------------- | ------------------------------------------------------------- |
| [src/router.ts](src/router.ts)   | The routes: intents, rules, a subroute and a confidence limit |
| [src/actions.ts](src/actions.ts) | What happens for each route, checked by the compiler          |
| [src/demo.ts](src/demo.ts)       | Routes loosely worded tickets and explains one decision       |
| [src/server.ts](src/server.ts)   | The same router behind an HTTP endpoint                       |
| [src/large.ts](src/large.ts)     | A second app: a service desk with 512 intents, read from [data](data) |
| [src/lazy.ts](src/lazy.ts)       | The same service desk, where each department loads when it is first needed |
| [src/questions.ts](src/questions.ts) | Asks questions about a message with `choice`, `noul` and `classifier` |
| [src/values.ts](src/values.ts) | Takes values out of emails with `extract`, and routes on them |
| [src/issues.ts](src/issues.ts) | Finds every problem in a message, also those without a team |

## Run it

You need Node 22.18 or later, which runs TypeScript without a build. Until the first release, the example uses the package in this repository, so build that first. This needs stable Rust and pnpm 12.

```sh
cd packages/node
pnpm install
pnpm build

cd ../../examples/node
pnpm install
pnpm demo
```

Start the server with `pnpm start`, then send it a ticket:

```sh
curl http://127.0.0.1:3000/tickets \
  -H "content-type: application/json" \
  -d '{"from": "ann", "plan": "free", "amount": 20, "text": "I want a refund"}'
```

```json
{"route":"refund-auto","confidence":1,"action":"Refunded 20 euro to ann"}
```

The actions only return a line of text. Replace them with calls to your own systems.

## Loose wording

A ticket does not have to repeat an example. "Website not seem working" is an incident, because "not seem working" means the same as "does not work" and "website" is in an example too. Typos and other word forms count as well.

It works on words, not on meaning. "any idea when it gets here?" shares too few words with the examples of `tracking`, so it goes to `human`. To route such tickets, add one as an example.

## Questions

`pnpm demo:questions` does not route. It asks which team a message is for (`choice`), whether a customer's problem is solved (`noul`), and two questions at once (`classifier`). The app then decides what to do with the answers.

An answer can be unclear: its value is `undefined` when no label scores high enough. Decide what your app does then. The example leaves the ticket open, asks a person, or asks the customer.

## Values

`pnpm demo:values` takes an amount, an order number and a name out of emails, and routes on them: a refund of 500 or more goes to `refund-review`. It also asks one question about two subjects, with `clues`: the login is solved, the export is not.

## Issues

`pnpm demo:issues` finds what a message reports as broken, without a list of what can break. "checkout failing and site timeout" gives two issues, and neither fits a team, so both are `unknown` with their name. A parcel that never arrived goes to `shipping`.

## Many intents

`pnpm demo:large` learns 512 intents from 2,136 examples. The examples are not in the code: [data](data) has one JSON file per department, and [src/service-desk.ts](src/service-desk.ts) turns them into routes. The phrases were generated from templates, so replace them with what your users write.

The routes have three levels: department, subject and kind of request, such as `it.printer.slow`. Keep such levels. In one flat list, "the printer is slow" and "the printer is broken" share most of their words, and the router reports more than a thousand clashes. With levels, a message that only names its subject also stops there: "question about my headset" goes to `it.headset`.

## Lazy loading

`pnpm demo:lazy` starts with a small router that only picks the department. The first message for a department imports its file and learns it. Later messages use the router that is already there. On an Apple Silicon laptop the first message takes about 10 ms, and the next ones less than 0.1 ms.

Use this when a process handles few of the subjects, or has to start fast. Learning all 512 intents at the start takes about 100 ms, so a server does not need it. Two costs: the first router needs its own examples, and a clash inside a department shows up when it loads, not when the app starts.

## Try

- Send a ticket in your own words. If it goes to the wrong route, add it as an example in `src/router.ts`.
- Rename a route. `pnpm check` shows that its action no longer fits.
- Add a second route with the intent of `cancel`. The app does not start, and says which routes clash.
