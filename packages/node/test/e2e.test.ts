// What a user does: install the packed package in an empty project and use it there.
import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { copyFile, link, mkdir, mkdtemp, readFile, readdir, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { promisify } from "node:util";
import type { DispatchContext } from "sortline";

const run = promisify(execFile);
const root = fileURLToPath(new URL("..", import.meta.url));
let folder: string;
let app: string;
let sdk: typeof import("sortline");

// Windows can only start npm through a shell.
const npm = (cwd: string, ...args: string[]) =>
  run("npm", args, { cwd, shell: process.platform === "win32" });

before(async () => {
  folder = await mkdtemp(join(tmpdir(), "sortline-e2e-"));
  app = join(folder, "app");
  const platform = join(folder, "platform");
  await Promise.all([mkdir(app), mkdir(platform)]);

  const { version, napi } = JSON.parse(await readFile(join(root, "package.json"), "utf8"));
  // The package for this platform holds the addon, as it will on npm.
  const addon = (await readdir(root)).find((file) => file.endsWith(".node"));
  assert.ok(addon, "Run `pnpm build` first.");
  const name = basename(addon, ".node").replace(`${napi.binaryName}.`, `${napi.packageName}-`);
  // Security checks can hold up the first load of a new binary for seconds, so link to the known
  // one. A link cannot cross disks, a copy can.
  const [from, to] = [join(root, addon), join(platform, addon)];
  await link(from, to).catch(() => copyFile(from, to));
  await writeFile(join(platform, "package.json"), JSON.stringify({ name, version, main: addon }));
  await writeFile(join(app, "package.json"), JSON.stringify({ name: "app", private: true }));

  await npm(root, "pack", "--pack-destination", folder);
  await npm(
    app,
    "install",
    "--offline",
    "--ignore-scripts",
    "--no-audit",
    "--no-fund",
    join(folder, `sortline-${version}.tgz`),
    platform,
  );

  const installed = createRequire(join(app, "index.js")).resolve("sortline");
  assert.ok(installed.includes("node_modules"), installed);
  sdk = await import(pathToFileURL(installed).href);
});

after(() =>
  rm(folder, { recursive: true, force: true }).catch((error) => {
    // Windows does not delete an addon that this process has loaded.
    if (process.platform !== "win32" || error.code !== "EPERM") throw error;
  }),
);

test("a support inbox answers, escalates and asks", async () => {
  const { sortline, intent, field, and } = sdk;
  const outbox: string[] = [];
  const send = (action: string) => async ({ input }: DispatchContext) => {
    await new Promise(setImmediate);
    outbox.push(`${action} ${input.from}`);
  };
  const refund = intent.like([
    "I want a refund",
    "give me my money back",
    "return my order for a refund",
  ]);
  const inbox = sortline({
    routes: [
      {
        name: "refund-vip",
        when: and(refund, field("customer.plan").eq("enterprise")),
        priority: 2,
        handle: send("call"),
      },
      { name: "refund", when: refund, threshold: 0.8, priority: 1, handle: send("refund") },
      { name: "refund-unsure", when: refund, handle: send("ask") },
      {
        name: "cancel",
        when: intent.like(["cancel my order", "stop the delivery", "I no longer need the order"]),
        handle: send("cancel"),
      },
      {
        name: "tracking",
        when: intent.like(["where is my package", "track my order", "when will it arrive"]),
        handle: send("track"),
      },
    ],
    fallback: { name: "human", handle: send("escalate") },
  });
  const messages = [
    ["ann", "I want a refund", "free", "refund", "refund"],
    ["bob", "I want a refund", "enterprise", "refund-vip", "call"],
    ["cas", "can i get my money back please", "free", "refund-unsure", "ask"],
    ["dee", "I'd like to cancle my ordr", "free", "cancel", "cancel"],
    ["eli", "Where is my package?!", "free", "tracking", "track"],
    ["fay", "I do not want a refund", "free", "human", "escalate"],
    ["gus", "Do you have vacancies?", "enterprise", "human", "escalate"],
  ];

  const decisions = await Promise.all(
    messages.map(([from, text, plan]) => inbox.dispatch({ from, text, customer: { plan } })),
  );

  assert.deepEqual(
    decisions.map(({ route }) => route),
    messages.map(([, , , route]) => route),
  );
  assert.deepEqual(outbox.sort(), messages.map(([from, , , , action]) => `${action} ${from}`).sort());
});

test("a log pipeline sorts lines into kinds of errors", () => {
  const { sortline, intent, field, or } = sdk;
  const router = sortline({
    routes: [
      {
        name: "error",
        when: or(field("level").in(["error", "fatal"]), field("status").gte(500)),
        routes: [
          {
            name: "user",
            when: intent.like(["invalid email address", "wrong password", "missing required field"]),
          },
          {
            name: "system",
            when: intent.like(["out of memory", "connection refused", "no space left on device"]),
          },
          {
            name: "application",
            when: intent.like(["null pointer exception", "failed to parse json", "division by zero"]),
          },
        ],
      },
      { name: "slow", when: field("ms").gt(1000) },
    ],
    fallback: { name: "ignore" },
  });
  const testcases = [
    ['{"level":"error","msg":"connect ECONNREFUSED 10.0.4.17:6379"}', "error.system"],
    ['{"level":"fatal","msg":"java.lang.OutOfMemoryError: Java heap space"}', "error.system"],
    ['{"level":"error","msg":"wrong password for user 88213"}', "error.user"],
    ['{"level":"ERROR","msg":"java.lang.NullPointerException at Cart.java:41"}', "error.application"],
    ['{"level":"info","status":503,"msg":"GET /api/orders"}', "error"],
    ['{"level":"info","status":200,"ms":2400,"msg":"GET /api/orders"}', "slow"],
    ['{"level":"info","status":200,"ms":12,"msg":"wrong password hint shown"}', "ignore"],
    ['{"level":null,"msg":""}', "ignore"],
  ];
  for (const [line, expected] of testcases) {
    const { msg, ...fields } = JSON.parse(line);
    assert.equal(router.route({ ...fields, text: msg }).route, expected, line);
  }
});

test("a help desk closes only what an email says is solved", () => {
  const { choice, noul } = sdk;
  const topic = choice({
    login: ["I can not log in", "the login page", "my password is not accepted"],
    export: ["the export of my report", "export to a file", "the exported file is empty"],
    invoice: ["a question about my invoice", "the amount on the bill", "wrong charge"],
  });
  const solved = noul({
    yes: ["it works again", "the problem is solved", "thanks, that fixed it"],
    no: ["it still does not work", "the problem is back", "that did not help"],
  });
  const testcases: [name: string, email: string, whole: boolean | undefined, topics: object][] = [
    [
      "one solved, one not",
      `Hi Sam,

      Thanks for your help. The login works again since this morning. The export still does not
      work, the file is empty.

      Regards,
      Ann`,
      undefined,
      { login: true, export: false },
    ],
    [
      "the other way around",
      `Hi Sam,

      The export is still not working for large projects. The login problem is solved, thank you.

      Bob`,
      undefined,
      { export: false, login: true },
    ],
    [
      "in one sentence",
      "Hi, the login works again but the export still does not work. Cas",
      undefined,
      { login: true, export: false },
    ],
    [
      "the outcome is in a later sentence",
      `Hello,

      I could not log in last week. I cleared the cache as you said and that fixed it.

      Then the export of our yearly report. I tried your new version, but that did not help.

      Kind regards,
      Dee`,
      undefined,
      { login: true, export: false },
    ],
    [
      "both solved",
      `I can log in again, that problem is solved. The export works again too.

      Eli`,
      true,
      { login: true, export: true },
    ],
    [
      "a new subject",
      `My password is accepted again, so that problem is solved.

      I also have a question about my invoice. Why is the amount higher than last month?

      Fay`,
      true,
      { login: true, invoice: undefined },
    ],
    [
      "a reply above an earlier message",
      `Hi, I can log in again. The problem is solved.

      Gus

      On Mon, 14 Dec 2026 at 09:12, Support <help@example.com> wrote:
      > Sorry to hear that the export still does not work.`,
      true,
      { login: true },
    ],
    ["neither", "Hi,\n\nDo you have vacancies?\n\nHal", undefined, {}],
  ];
  for (const [name, indented, whole, topics] of testcases) {
    const email = indented.replace(/^ +/gm, "");
    const parts = topic.split(email).filter(({ value }) => value !== undefined);
    const found = parts.map(({ value, text }) => [value, solved.classify(text).value]);
    assert.deepEqual(found, Object.entries(topics), name);
    assert.equal(solved.classify(email).value, whole, name);
  }
});

test("a shop routes an email on what it says and the values in it", () => {
  const { and, choice, classifier, extract, field, intent, noul, sortline } = sdk;
  const solved = {
    yes: ["it works again", "the problem is solved", "that fixed it"],
    no: ["it still does not work", "the problem is back", "that did not help"],
  };
  const read = classifier({
    team: choice({
      billing: ["wrong charge on my invoice", "I want a refund", "I was charged twice"],
      shipping: ["where is my parcel", "my order has not arrived"],
    }),
    loginSolved: noul(solved, { clues: ["login", "log in", "password"] }),
    amount: extract.number(["a refund of {25} euros", "I was charged {25}", "I paid {25}"]),
    orderId: extract.text(["my order number is {A-1043}", "order {A-1043}"]),
    name: extract.text(["my name is {Anna de Vries}", "kind regards, {Anna}"]),
  });
  const refund = intent.like(["I want a refund", "give me my money back"]);
  const router = sortline({
    routes: [
      { name: "review", when: and(refund, field("amount").gte(500)), priority: 2 },
      { name: "refund", when: and(refund, field("orderId").isNotNull()), priority: 1 },
      { name: "track", when: and(field("team").eq("shipping"), field("orderId").isNotNull()) },
    ],
    fallback: { name: "human" },
  });
  const testcases: [email: string, route: string, values: object][] = [
    [
      `Hello,

      On 12/05/2026 I was charged €1,250.00 for order B-2291, but I returned the sofa.
      I want a refund please. The login problem is solved by the way.

      Kind regards,
      Marieke van Dam`,
      "review",
      { loginSolved: true, amount: 1250, orderId: "B-2291", name: "Marieke van Dam" },
    ],
    [
      `Hi, I paid 40 euros for order C-17 and it is broken. Give me my money back.

      I still can not log in either, resetting my password did not help.`,
      "refund",
      { loginSolved: false, amount: 40, orderId: "C-17", name: undefined },
    ],
    [
      `Where is my parcel? My order number is D-88.

      > I was charged 900 euros`,
      "track",
      { loginSolved: undefined, amount: undefined, orderId: "D-88", name: undefined },
    ],
    [
      "Where is my parcel?",
      "human",
      { loginSolved: undefined, amount: undefined, orderId: undefined, name: undefined },
    ],
  ];
  for (const [indented, route, expected] of testcases) {
    const text = indented.replace(/^ +/gm, "");
    const { team, loginSolved, amount, orderId, name } = read.classify(text);
    const values = {
      loginSolved: loginSolved.value,
      amount: amount.value,
      orderId: orderId.value,
      name: name.value,
    };
    assert.deepEqual(values, expected, text);
    assert.equal(router.route({ text, team: team.value, ...values }).route, route, text);
  }
});

test("a decision survives JSON, for logging or a queue", () => {
  const { sortline, intent } = sdk;
  const router = sortline({ routes: [{ name: "refund", when: intent.like("I want a refund") }] });
  for (const text of ["a refund please", "nice weather", "", "退款 🙏 \ud800"]) {
    const decision = router.route(text);
    assert.deepEqual(JSON.parse(JSON.stringify(decision)), decision);
  }
});

test("works in every way an app can start it", async () => {
  const routes = `[{ name: "refund", when: intent.like("I want a refund") }]`;
  const use = `console.log(sortline({ routes: ${routes} }).route("I want a refund").route);`;
  const testcases = [
    ["module.mjs", `import { sortline, intent } from "sortline"; ${use}`],
    ["common.cjs", `const { sortline, intent } = require("sortline"); ${use}`],
    [
      "workers.mjs",
      `import { Worker, isMainThread } from "node:worker_threads";
      import { sortline, intent } from "sortline";
      if (isMainThread) {
        const exits = [1, 2, 3].map(() => new Promise((resolve, reject) =>
          new Worker(new URL(import.meta.url)).on("exit", resolve).on("error", reject)));
        if ((await Promise.all(exits)).some((code) => code !== 0)) process.exit(1);
      }
      if (isMainThread) { ${use} } else { sortline({ routes: ${routes} }).route("I want a refund"); }`,
    ],
  ];
  await Promise.all(
    testcases.map(async ([file, source]) => {
      await writeFile(join(app, file), source);
      const { stdout } = await run(process.execPath, [file], { cwd: app });
      assert.equal(stdout.trim(), "refund", file);
    }),
  );
});

test("the installed types check an app", async () => {
  const source = (name: string) => `import { sortline, intent, type Decision } from "sortline";
    const router = sortline({ routes: [{ name: "refund", when: intent.like("I want a refund") }] });
    const decision: Decision<"${name}"> = router.route("I want a refund");`;
  await Promise.all([
    writeFile(join(app, "right.mts"), source("refund")),
    writeFile(join(app, "wrong.mts"), source("refnud")),
  ]);
  const tsc = join(root, "node_modules/typescript/bin/tsc");
  // Without the types of Node or skipLibCheck: the package may not lean on either.
  const check = (file: string) =>
    run(process.execPath, [tsc, "--noEmit", "--strict", "--module", "nodenext", "--types", "", file], {
      cwd: app,
    });
  await Promise.all([
    check("right.mts"),
    assert.rejects(check("wrong.mts"), ({ stdout }) => {
      assert.match(stdout, /^wrong\.mts.*"refund".*"refnud"/s);
      return true;
    }),
  ]);
});

test("an app with clashing routes does not start, and says why", async () => {
  await writeFile(
    join(app, "clash.mjs"),
    `import { sortline, intent } from "sortline";
    sortline({ routes: [
      { name: "welcome", when: intent.like("user says hello") },
      { name: "greeting", when: intent.like("user says hi") },
    ] });
    console.log("started");`,
  );
  await assert.rejects(run(process.execPath, ["clash.mjs"], { cwd: app }), ({ code, stdout, stderr }) => {
    assert.equal(code, 1);
    assert.equal(stdout, "");
    assert.match(stderr, /SortlineConfigError: Routes "welcome" and "greeting" clash/);
    return true;
  });
});
