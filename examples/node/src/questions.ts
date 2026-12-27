import { choice, classifier, noul, type Answer } from "sortline";

// One label out of several.
const team = choice({
  billing: ["wrong charge on my invoice", "payment problem", "I was charged twice"],
  shipping: ["where is my parcel", "the box was empty", "my order has not arrived"],
  tech: ["the product does not work", "I get an error", "the app keeps crashing"],
});

// Yes, no, or unclear. A no needs examples too.
const refund = noul({
  yes: ["I want a refund", "give me my money back"],
  no: ["I do not want a refund", "a replacement is fine", "please send a new one"],
});

const solved = noul({
  yes: ["it works again", "the problem is solved", "thanks, that fixed it"],
  no: ["it still does not work", "the problem is back", "that did not help"],
});

// All questions about the same message.
const triage = classifier({ team, refund });

const show = ({ value, confidence }: Answer<unknown>) => `${value ?? "unclear"} (${confidence.toFixed(2)})`;

console.log("choice: which team is it for?");
console.table(
  [
    "there is a wrong charge on the invoice",
    "my parcel still has not arrived",
    "the app crashed on me again",
    "do you have any vacancies?",
  ].map((text) => ({ text, team: show(team.classify(text)) })),
);

console.log("\nnoul: is the problem solved?");
console.table(
  [
    "thank you, everything works again",
    "that fixed it, you can close this",
    "sadly that didn't help",
    "the problem came back this morning",
    "I will try it tonight",
  ].map((text) => {
    const answer = solved.classify(text);
    // Unclear is not a no, so the ticket waits.
    const ticket = answer.value === undefined ? "wait" : answer.value ? "close" : "reopen";
    return { text, solved: show(answer), ticket };
  }),
);

/** The answers are facts. What to do with them is up to the app. */
function nextStep({ team, refund }: ReturnType<typeof triage.classify>): string {
  if (team.value === undefined) return "ask a person to read it";
  if (refund.value === true) return `${team.value}: start a refund`;
  if (refund.value === false) return `${team.value}: solve it without a refund`;
  return `${team.value}: ask what the customer wants`;
}

console.log("\nclassifier: both questions about one message");
console.table(
  [
    "The box arrived empty and I want my money back",
    "The box was empty, a replacement is fine",
    "I was charged twice, give me my money back",
    "I get an error when I log in",
    "good morning",
  ].map((text) => {
    const answers = triage.classify(text);
    return { text, team: show(answers.team), refund: show(answers.refund), next: nextStep(answers) };
  }),
);

const text = "The box arrived empty and I want my money back";
console.log(`\nWhy "${text}" is for shipping:`);
for (const { label, confidence, terms } of team.classify(text).scores) {
  console.log(`  ${label} ${confidence.toFixed(2)} ${terms.join(", ")}`);
}
