// Mỗi chuỗi phải có đủ hai ngôn ngữ với cùng chỗ điền, mọi khoá trong mã phải tồn tại, và không
// khoá nào thừa.
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const js = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "ui", "js");
const { STRINGS } = await import(pathToFileURL(path.join(js, "strings.js")).href);
const source = readdirSync(js, { recursive: true }).filter((f) => f.endsWith(".js") && f !== "strings.js").map((f) => readFileSync(path.join(js, f), "utf8")).join("\n");
const problems = [];
const holes = (s) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join();
for (const [key, pair] of Object.entries(STRINGS)) {
  if (pair.length !== 2 || pair.some((s) => !s.trim())) problems.push(`${key}: needs vi and en`);
  else if (holes(pair[0]) !== holes(pair[1])) problems.push(`${key}: placeholders differ`);
}
const literals = new Set([...source.matchAll(/"([a-z]+(?:\.[\w-]+)?)"/g)].map((m) => m[1]));
const prefixes = [...new Set([...source.matchAll(/\bt\(`([\w.]+)\$\{/g)].map((m) => m[1]))];
for (const m of source.matchAll(/\bt\("([^"]+)"/g)) if (!STRINGS[m[1]]) problems.push(`${m[1]}: used but not defined`);
for (const key of Object.keys(STRINGS)) if (!literals.has(key) && !prefixes.some((p) => key.startsWith(p))) problems.push(`${key}: never used`);
if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`${Object.keys(STRINGS).length} strings, both languages complete.`);
