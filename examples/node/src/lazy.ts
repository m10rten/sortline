import { intent, sortline } from "sortline";
import { messages, toRoutes, type Subjects } from "./service-desk.ts";

// Small, so it is ready at once. It only knows which department a message is for.
const departments = sortline({
  routes: [
    { name: "it", when: intent.like(["laptop", "monitor", "keyboard", "headset", "printer", "docking station", "webcam", "smartphone"]) },
    { name: "software", when: intent.like(["email client", "calendar app", "chat app", "video call tool", "password manager", "spreadsheet editor", "vpn", "antivirus"]) },
    { name: "facilities", when: intent.like(["coffee machine", "fridge", "dishwasher", "whiteboard", "projector", "standing desk", "water cooler", "air conditioner"]) },
    { name: "leave", when: intent.like(["vacation", "parental leave", "sick leave", "sabbatical", "unpaid leave", "bereavement leave", "study leave", "public holiday swap"]) },
    { name: "benefits", when: intent.like(["health insurance", "pension plan", "gym membership", "bicycle scheme", "lunch subscription", "child care", "stock plan", "public transport card"]) },
    { name: "training", when: intent.like(["language course", "first aid course", "leadership program", "conference ticket", "coding workshop", "mentor program", "safety training", "presentation class"]) },
    { name: "travel", when: intent.like(["business flight", "hotel room", "rental car", "train ticket", "travel visa", "airport taxi", "travel insurance", "parking spot"]) },
    { name: "finance", when: intent.like(["expense claim", "company credit card", "salary advance", "purchase order", "supplier invoice", "annual bonus", "tax statement", "team budget"]) },
  ],
  fallback: { name: "human" },
});

async function load(department: string) {
  const file: { default: Subjects } = await import(`../data/${department}.json`, { with: { type: "json" } });
  return sortline({ routes: toRoutes(file.default), fallback: { name: "other" } });
}

// Keeps the promise, not the router, so messages that arrive together load a department once.
const loaded = new Map<string, ReturnType<typeof load>>();

async function route(text: string): Promise<string> {
  const department = departments.route({ text }).route;
  if (department === "human") return department;
  let router = loaded.get(department);
  if (!router) {
    router = load(department);
    loaded.set(department, router);
  }
  return `${department}.${(await router).route({ text }).route}`;
}

const rows = [];
for (const text of messages) {
  const before = loaded.size;
  const start = performance.now();
  const name = await route(text);
  rows.push({ text, route: name, loaded: loaded.size > before ? "yes" : "", ms: (performance.now() - start).toFixed(2) });
}
console.table(rows);
