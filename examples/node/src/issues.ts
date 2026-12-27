import { choice, classifier, extract } from "sortline";

// What you have a team for. Nothing here says checkout, site or export.
const topic = choice({
  billing: ["my invoice is wrong", "I was charged twice", "the amount on my bill"],
  shipping: ["my parcel never arrived", "the delivery is late", "where is my package"],
});

const read = classifier({
  // How a problem sounds. The braces show where the thing with the problem stands.
  issues: extract.subjects(
    [
      "{checkout} is failing",
      "{the site} times out",
      "{search} does not work",
      "I can not open {the dashboard}",
      "{the app} crashes",
      "{the page} is blank",
      "{the report} is slow",
      "{the total} is wrong",
      "{my order} is missing",
      "{the parcel} never arrived",
      "{the export} gives an error",
      "{the connection} keeps dropping",
    ],
    { unlike: ["{it} works again", "{the problem} is solved", "thank you"] },
  ),
  orderId: extract.text(["my order number is {A-1043}", "order {A-1043}"]),
});

const messages = [
  "checkout failing and site timeout",
  `Hi,

My parcel for order B-2291 never arrived. Also, the tracking page is blank and I can't open the returns portal.

Kind regards,
Marieke`,
  "The login works again, thank you!",
];

for (const text of messages) {
  const { issues, orderId } = read.classify(text);
  console.log(`\n${text.replace(/^/gm, "> ")}`);
  console.log(`order: ${orderId.value ?? "not given"}`);
  for (const issue of issues.value) {
    const team = topic.classify(issue.text).value ?? "unknown";
    console.log(`${team} - ${issue.name} (${JSON.stringify(issue.text)})`);
  }
}
