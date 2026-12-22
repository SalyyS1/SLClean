// Nối vào app thật đang chạy với cổng DevTools (launch-app-with-devtools-port.ps1): chờ quét xong,
// in số liệu, đi qua mọi màn hình và chụp ảnh. Tham số --fixture <thư mục> dọn thử đúng thư mục đó
// qua lệnh thật; không có tham số thì không xoá gì.
// Dùng: node scripts/check-real-app.mjs [port] [--fixture <dir>]
import { chromium } from "playwright-core";
import { existsSync } from "node:fs";
import { mkdir } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
const port = Number(args.find((a) => /^\d+$/.test(a)) ?? 9223);
const fixture = args.includes("--fixture") ? path.resolve(args[args.indexOf("--fixture") + 1]) : null;
const shots = path.join(path.dirname(fileURLToPath(import.meta.url)), "shots");
await mkdir(shots, { recursive: true });

let page;
for (let i = 0; i < 40 && !page; i++) {
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`).catch(() => null);
  page = browser?.contexts().flatMap((c) => c.pages()).find((p) => p.url().includes("tauri"));
  if (!page) await new Promise((r) => setTimeout(r, 500));
}
if (!page) throw new Error(`no SLClean window on DevTools port ${port}`);
const errors = [];
page.on("pageerror", (e) => errors.push(String(e)));
page.on("console", (m) => m.type() === "error" && errors.push(m.text()));

const started = Date.now();
await page.waitForFunction(() => document.querySelector("#clean-hero") && !document.querySelector(".progress"), null, { timeout: 10 * 60 * 1000 });
console.log(`scan finished ${((Date.now() - started) / 1000).toFixed(1)} s after connecting`);
console.log((await page.innerText(".head")).replace(/\s+/g, " "));
console.log((await page.innerText(".scroll")).replace(/\n+/g, " | "));
await page.screenshot({ path: path.join(shots, "real-clean.png") });

const settle = async (ms) => {
  await page.waitForFunction(() => !document.querySelector(".progress"), null, { timeout: ms }).catch(() => errors.push("a screen kept loading"));
  await page.waitForTimeout(300);
};
for (const [screen, parts] of [["apps", ["installed", "leftovers"]], ["tools", ["startup", "memory", "tweaks", "sessions"]], ["storage", ["folders"]], ["log", []], ["settings", []]]) {
  await page.click(`[data-screen="${screen}"]`);
  for (const part of parts.length ? parts : [null]) {
    if (part) await page.click(`[data-key="seg-${part}"]`);
    if (part === "folders") await page.click(".empty .btn.main");
    await page.waitForTimeout(200);
    await settle(4 * 60 * 1000);
    const name = `real-${screen}${part ? `-${part}` : ""}`;
    console.log(`${name}: ${await page.locator(".row").count()} rows`);
    await page.screenshot({ path: path.join(shots, `${name}.png`) });
  }
}

if (fixture) {
  const [r] = await page.evaluate((p) => window.__TAURI__.core.invoke("clean", { items: [{ id: "fixture", paths: [p], keep_root: false }], toTrash: false }), fixture);
  console.log("fixture:", JSON.stringify(r));
  if (existsSync(fixture)) errors.push("fixture was not removed");
}
await page.click('[data-screen="clean"]');
if (errors.length) {
  console.error(errors.join("\n"));
  process.exit(1);
}
process.exit(0);
