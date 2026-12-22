// Mở giao diện trong Chrome headless với backend giả, đi qua mọi màn hình và các luồng chính, và
// chụp ảnh vào scripts/shots. Bắt lỗi giao diện sớm mà không cần build Rust.
import { chromium } from "playwright-core";
import { createServer } from "node:http";
import { existsSync } from "node:fs";
import { mkdir, readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { installFakeBackend } from "./ui-fixture.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.join(here, "..", "ui");
const shots = path.join(here, "shots");
await mkdir(shots, { recursive: true });

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".png": "image/png", ".woff2": "font/woff2" };
// Cùng CSP với app thật để lỗi bị chặn lộ ra ngay ở đây.
const csp = JSON.parse(await readFile(path.join(here, "..", "src-tauri", "tauri.conf.json"), "utf8")).app.security.csp;
const server = createServer(async (req, res) => {
  const file = path.join(root, path.normalize(decodeURIComponent(new URL(req.url, "http://x").pathname)).replace(/^[\\/]+$/, "index.html"));
  const body = file.startsWith(root) ? await readFile(file).catch(() => null) : null;
  res.writeHead(body ? 200 : 404, { "content-type": TYPES[path.extname(file)] ?? "text/plain", "content-security-policy": csp });
  res.end(body ?? "");
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const url = `http://127.0.0.1:${server.address().port}/`;

const executablePath = [process.env.CHROME_BIN, "C:/Program Files/Google/Chrome/Application/chrome.exe", "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe", "/usr/bin/google-chrome"].find((p) => p && existsSync(p));
const browser = await chromium.launch({ executablePath, headless: true });
const problems = [];
let checks = 0;
const ok = (cond, what) => {
  checks++;
  if (!cond) problems.push(what);
};

async function open({ lang = "vi", theme = "light", width = 1180, height = 660, deviceScaleFactor = 1, ...options } = {}) {
  const page = await browser.newPage({ viewport: { width, height }, colorScheme: theme, deviceScaleFactor });
  page.on("pageerror", (e) => problems.push(`page error: ${e}`));
  page.on("console", (m) => m.type() === "error" && !/404/.test(m.text()) && problems.push(`console: ${m.text()}`));
  await page.addInitScript(installFakeBackend, { lang, ...options });
  await page.goto(url);
  await page.waitForSelector("#clean-hero");
  return page;
}
const scanned = (page) => page.waitForFunction(() => !document.querySelector(".progress") && document.querySelector('[data-key="go"]:not(:disabled)'));
const go = (page, id) => page.click(`[data-screen="${id}"]`);
const part = async (page, id) => { await page.click(`[data-key="seg-${id}"]`); await page.waitForTimeout(120); };
const calls = (page, name) => page.evaluate((n) => window.__calls.filter(([c]) => c === n).map(([, a]) => a), name);
const shot = (page, name) => page.screenshot({ path: path.join(shots, `${name}.png`) });
const total = async (page) => (await page.textContent(".hero .total")).replace(/\s+/g, " ").trim();
/** Màn hình vẽ lại ở khung hình kế tiếp, nên chờ con số thay vì đọc ngay. */
const totalIs = async (page, start, what) => {
  const good = await page.waitForFunction((x) => document.querySelector(".hero .total").textContent.startsWith(x), start, { timeout: 3000 }).then(() => true, () => false);
  ok(good, `${what}: ${await total(page)}`);
};
const fits = (page) => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth && [...document.querySelectorAll(".head, .scroll, .actionbar")].every((e) => e.scrollWidth <= e.clientWidth + 1));

async function cleaning() {
  const page = await open({ slow: 250 });
  await page.waitForSelector(".progress");
  await shot(page, "clean-scanning");
  await scanned(page);
  await shot(page, "clean");
  // 0,42 + 0,76 + 0,38 + 0,54 + 0,45 + 0,68 + 0,12 GB: mục cần admin không được tính.
  await totalIs(page, "3,35", "safe items are pre-selected");
  ok((await page.textContent(".notice")).includes("7,25"), "locked admin space is offered separately");
  ok((await calls(page, "record_snapshot")).length === 1, "a finished scan is recorded once");
  await page.click('[data-key="o:safe/package"]');
  await page.click("text=uv — cache");
  ok((await page.textContent(".detail")).includes("3,30 GB"), "hard-linked space is explained");
  await shot(page, "clean-detail");
  await page.click('[data-key="i:npm-cache"]');
  await totalIs(page, "2,97", "unticking lowers the total");
  ok(await page.evaluate(() => document.querySelector('[data-key="g:safe/package"]').indeterminate), "group shows a partial tick");
  ok(await page.evaluate(() => document.activeElement.dataset.key === "i:npm-cache"), "keyboard focus survives a repaint");
  await page.click('[data-key="g:review/temp"]');
  await page.click('[data-key="g:rebuild/build"]');
  // D:\tmp\old\web\node_modules nằm trong D:\tmp đang được chọn nên không cộng lần nữa.
  await totalIs(page, "19,7", "nested folders count once");
  await page.click('[data-key="g:rebuild/build"]');
  await page.click('[data-key="g:review/temp"]');
  await page.click('[data-key="go"]');
  ok((await page.textContent("dialog")).includes("Edge"), "asks to close running apps");
  await page.waitForTimeout(80);
  await shot(page, "clean-confirm");
  await page.click("dialog .btn.main");
  await page.waitForSelector(".notice:has-text('Đã dọn')");
  const [sent] = await calls(page, "clean");
  const temp = sent.items.find((i) => i.id === "user-temp");
  ok(temp.min_age_hours === 24 && temp.excludes.length === 1, "age and nesting rules reach the cleaner");
  ok(!sent.items.some((i) => ["wu-download", "npm-cache"].includes(i.id)), "locked and unticked items are not sent");
  ok((await page.textContent(".notice")).includes("Edge"), "items with open files are named");
  await shot(page, "clean-done");
  await page.close();
}

async function storage() {
  const page = await open();
  await go(page, "storage");
  await shot(page, "storage-start");
  await page.click("text=Quét ổ đĩa");
  await page.click(".row:has-text('C:\\\\')");
  await page.click(".row:has-text('Users')");
  ok((await page.textContent(".crumbs")).includes("Users"), "folders can be opened");
  await page.click(".crumbs .link");
  await shot(page, "storage-folders");
  await part(page, "files");
  ok(await page.isDisabled('[data-key="f:D:\\\\pagefile.sys"]'), "files in use by Windows cannot be picked");
  await page.click("input[data-key*='Recording']");
  await shot(page, "storage-files");
  await part(page, "dupes");
  ok(!(await page.isVisible(".actionbar")), "the action bar of another view does not linger");
  await page.click(".btn.main");
  await page.click("text=Chọn các bản thừa");
  ok(await page.isDisabled('[data-key="d:D:\\\\Drive\\\\SkyPvP.zip"]'), "the last copy of a file cannot be picked");
  await shot(page, "storage-dupes");
  await page.click(".actionbar .main");
  await page.click("dialog .btn.main");
  await page.waitForSelector(".toast");
  ok((await calls(page, "clean"))[0].toTrash === true, "personal files go to the Recycle Bin by default");
  await page.close();
}

async function apps() {
  const page = await open();
  await go(page, "apps");
  await page.waitForSelector(".row:has-text('Old Game')");
  ok(!(await page.isVisible("text=Visual C++")), "components are hidden at first");
  await shot(page, "apps");
  await page.fill('[data-key="app-search"]', "block");
  ok((await page.locator(".row").count()) === 1, "search filters apps");
  await page.fill('[data-key="app-search"]', "");
  await page.click('[data-key="un:a2"]');
  await page.click("dialog .btn.main");
  await page.waitForSelector(".toast");
  ok(!(await page.isVisible(".row:has-text('Old Game')")), "an uninstalled app leaves the list");
  await part(page, "leftovers");
  await page.waitForSelector(".row:has-text('OldLauncher')");
  await page.click("text=/Chọn \\d+ mục an toàn/");
  ok(await page.isDisabled('[data-key="l:left:2"]'), "admin leftovers are locked");
  await shot(page, "apps-leftovers");
  await part(page, "upgrades");
  await page.waitForSelector(".row:has-text('Git')");
  await shot(page, "apps-upgrades");
  await page.close();
}

async function tools() {
  const page = await open();
  await go(page, "tools");
  await page.waitForSelector(".row:has-text('Steam')");
  await page.click('[data-key="s:s1"]');
  ok((await calls(page, "set_startup_enabled"))[0]?.enabled === false, "startup entries can be switched off");
  await shot(page, "tools-startup");
  for (const [id, text] of [["memory", "zen.exe"], ["tweaks", "Hiện đuôi file"], ["locks", ""], ["sessions", "shop"]]) {
    await part(page, id);
    if (text) await page.waitForSelector(`.row:has-text('${text}')`);
    await shot(page, `tools-${id}`);
  }
  ok(await page.isDisabled('[data-key="s:c3"]'), "pinned sessions cannot be deleted");
  await page.click(".row:has-text('shop') .name");
  await page.click(".detail .link");
  await page.fill("dialog textarea", "xong");
  await page.click("dialog .btn.main");
  await page.waitForTimeout(150);
  ok((await calls(page, "save_ai_session_note"))[0]?.note === "xong", "session notes are saved");
  await page.close();
}

async function logAndSettings() {
  const page = await open();
  await go(page, "log");
  await page.waitForSelector(".row:has-text('game')");
  await shot(page, "log");
  await go(page, "settings");
  await page.waitForSelector("text=thư mục này không còn");
  await shot(page, "settings");
  const theme = () => page.evaluate(() => document.documentElement.dataset.theme);
  await page.click('[data-key="theme"]');
  ok((await theme()) === "dark" && (await page.getAttribute('[data-key="seg-dark"]', "aria-pressed")) !== "false", "one click switches to dark");
  await page.click('[data-key="theme"]');
  ok((await theme()) === "light", "and back to light");
  await page.click('[data-key="seg-dark"]');
  ok(await page.evaluate(() => document.documentElement.dataset.theme === "dark"), "the theme can be fixed");
  await page.click('[data-key="seg-en"]');
  await page.waitForSelector("h1:has-text('Settings')");
  const saved = (await calls(page, "save_settings")).at(-1).settings;
  ok(saved.language === "en" && saved.simple_mode === true, "saving keeps settings this screen does not show");
  await page.close();
}

/** Thư mục vừa được thêm vào "không đụng tới" phải biến khỏi danh sách dọn mà không cần bấm quét lại. */
async function leftAlone() {
  for (const slow of [5, 150]) { // 150: thêm trong lúc lần quét đầu còn đang chạy
    const page = await open({ slow, folder: "C:\\Users\\an\\AppData\\Local\\uv" });
    if (slow === 5) await scanned(page);
    await go(page, "settings");
    await page.click('[data-key="add:excluded_roots"]');
    await page.waitForSelector(".row:has-text('Local\\\\uv')");
    await go(page, "clean");
    await scanned(page);
    ok((await calls(page, "scan_catalog")).length === 2, `excluding a folder scans once more (slow ${slow})`);
    await page.click('[data-key="go"]');
    await page.click('dialog [data-key="ok"], dialog .btn.main');
    await page.waitForFunction(() => window.__calls.some(([c]) => c === "clean"));
    const sent = (await calls(page, "clean"))[0].items.map((i) => i.id);
    ok(sent.length > 3 && !sent.includes("uv-cache"), `an excluded folder is not sent for cleaning (slow ${slow}): ${sent}`);
    await page.close();
  }
}

async function looks() {
  const dark = await open({ theme: "dark", lang: "en" });
  await scanned(dark);
  await shot(dark, "clean-dark-en");
  for (const id of ["storage", "apps", "tools", "log", "settings"]) {
    await go(dark, id);
    await dark.waitForTimeout(400);
    await shot(dark, `dark-${id}`);
  }
  await dark.close();
  const small = await open({ width: 900, height: 600 });
  await scanned(small);
  await shot(small, "clean-small");
  for (const id of ["clean", "storage", "apps", "tools", "log", "settings"]) {
    await go(small, id);
    await small.waitForTimeout(150);
    ok(await fits(small), `${id} fits a 900×600 window`);
  }
  await small.close();
}

/** Ảnh cho README và trang giới thiệu, chỉ chụp lại khi chạy với `--images`. */
async function images() {
  if (!process.argv.includes("--images")) return;
  for (const lang of ["vi", "en"]) {
    for (const theme of ["light", "dark"]) {
      const page = await open({ lang, theme, height: 720, deviceScaleFactor: 2 });
      await scanned(page);
      await page.screenshot({ path: path.join(here, "..", "docs", "img", `clean-${lang}-${theme}.png`) });
      await page.close();
    }
  }
}

const flows = { images, cleaning, storage, apps, tools, logAndSettings, leftAlone, looks };
await Promise.all(Object.entries(flows).map(([name, run]) => run().catch((e) => problems.push(`${name}: ${String(e).split("\n").slice(0, 3).join(" ")}`))));
await browser.close();
server.close();
if (problems.length) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`UI: ${checks} checks passed.`);
