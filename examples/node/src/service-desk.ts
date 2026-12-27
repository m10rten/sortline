import { intent, type Route } from "sortline";

/** What a file in `data` holds: example phrases per kind of request, per subject. */
export type Subjects = Record<string, Record<string, string[]>>;

/** One route per subject, with a subroute per kind of request. */
export function toRoutes(subjects: Subjects): Route[] {
  return Object.entries(subjects).map(([name, requests]) => ({
    name,
    routes: Object.entries(requests).map(([name, examples]) => ({ name, when: intent.like(examples) })),
  }));
}

/** None of these is an example in `data`. */
export const messages = [
  "my laptop wont start anymore, its broken",
  "why is the printer so slow today",
  "locked out of vpn again",
  "coffee machine ran out again",
  "can I book the projector for friday",
  "pls cancel my vacation",
  "am i eligible for parental leave",
  "what does the gym membership cost",
  "is it too late to join the first aid course",
  "my hotel room booking has a mistake",
  "has my expense claim been processed yet?",
  // Clear about the subject, not about the request. The route stops at the subject.
  "question about my headset",
  "what is the weather like tomorrow",
];
