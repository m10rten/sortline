import { readdirSync, readFileSync } from "node:fs";
import { basename } from "node:path";
import { sortline } from "sortline";
import { messages, toRoutes, type Subjects } from "./service-desk.ts";

const folder = new URL("../data/", import.meta.url);
const departments = readdirSync(folder).map((file) => ({
  name: basename(file, ".json"),
  subjects: JSON.parse(readFileSync(new URL(file, folder), "utf8")) as Subjects,
}));

const start = performance.now();
const router = sortline({
  routes: departments.map(({ name, subjects }) => ({ name, routes: toRoutes(subjects) })),
  fallback: { name: "human" },
});
const elapsed = performance.now() - start;

const intents = departments.flatMap(({ subjects }) => Object.values(subjects).flatMap(Object.values<string[]>));
console.log(`${intents.length} intents, ${intents.flat().length} examples, ready in ${elapsed.toFixed(0)} ms`);

console.table(
  messages.map((text) => {
    const { route, confidence } = router.route({ text });
    return { text, route, confidence: confidence.toFixed(2) };
  }),
);
