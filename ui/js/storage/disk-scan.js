// "Thư mục" và "File lớn" cùng đọc từ một lần quét ổ đĩa.
import { call, env, on, reveal } from "../backend.js";
import { h, onFrame } from "../dom.js";
import { ago, baseName, number, parentOf, size, tidyPath } from "../format.js";
import { t } from "../i18n.js";
import { removeItems } from "../remove-items.js";
import { attempt, button, card, check, empty, link, meter, progress, row, tag } from "../ui.js";

const data = { running: false, scan: null, used: new Map(), seen: { files: 0, bytes: 0 } };
const picked = new Set();
let trail = [];
let paint = () => {};
const repaint = onFrame(() => paint());

on("big-progress", (p) => {
  data.seen = p;
  if (data.running) repaint();
});

async function start() {
  Object.assign(data, { running: true, scan: null, seen: { files: 0, bytes: 0 } });
  picked.clear();
  trail = [];
  paint();
  data.scan = (await attempt(call("scan_big_files", { threshold: 100 * 1024 * 1024 }))) ?? null;
  const drives = (await call("list_drives").catch(() => null)) ?? [];
  data.used = new Map(drives.map((d) => [`${d.mount}\\`.toLowerCase(), d.total - d.free]));
  data.running = false;
  paint();
}

/** Ổ đĩa lấy số Windows báo đang dùng, để phần không quét được cũng hiện ra. */
const bytesOf = (n) => Math.max(n.bytes, data.used.get(n.path.toLowerCase()) ?? 0);

/** Phần chung khi chưa có kết quả; trả false khi đã có. */
function waiting(page, title, about) {
  if (data.running) {
    page.head(h("p", { class: "lede" }, t("storage.reading", { files: number(data.seen.files), size: size(data.seen.bytes) }), "  ", link(t("scan.stop"), () => call("cancel_scan"))), progress());
    page.list();
    return true;
  }
  if (data.scan) return false;
  page.head();
  page.list(empty(title, about, button(t("storage.scan"), start, "main"),
    !env.elevated && [t("storage.faster"), " ", link(t("admin.unlock"), () => attempt(call("relaunch_as_admin")))]));
  return true;
}

export function folders(page) {
  paint = () => {
    if (!page.alive()) return;
    if (waiting(page, t("folders.title"), t("folders.about"))) return;
    page.head(h("p", { class: "lede" }, t("folders.hint"), "  ", link(t("scan.again"), start)));
    const here = trail.at(-1);
    const nodes = [...(here ? here.children : data.scan.map)].sort((a, b) => bytesOf(b) - bytesOf(a));
    const total = here ? bytesOf(here) : nodes.reduce((s, n) => s + bytesOf(n), 0);
    const go = (depth) => ((trail = trail.slice(0, depth)), paint());
    const crumbs = h("div", { class: "crumbs" }, link(t("folders.root"), () => go(0)), trail.map((n, i) => ["›", i === trail.length - 1 ? h("b", {}, baseName(n.path)) : link(baseName(n.path), () => go(i + 1))]));
    const rows = nodes.filter((n) => n.bytes > 0).map((n) => row({
      name: here ? baseName(n.path) : n.path, sub: t("folders.files", { n: number(n.files) }), size: size(bytesOf(n)),
      onclick: n.children.length ? () => (trail.push(n), paint()) : () => reveal(n.path),
      note: h("div", { class: "bar" }, meter(total ? bytesOf(n) / total : 0)),
      tail: link(t("open"), (e) => (e.stopPropagation(), reveal(n.path)), { "data-key": `open:${n.path}` }),
    }));
    // Phần nằm trực tiếp ở thư mục này hoặc trong các thư mục nhỏ không được liệt kê riêng.
    const rest = here ? here.bytes - nodes.reduce((s, n) => s + n.bytes, 0) : 0;
    if (rest > 1024 * 1024) rows.push(row({ name: t("folders.rest"), size: size(rest), kind: "off", note: h("div", { class: "bar" }, meter(rest / total)) }));
    const unread = here ? bytesOf(here) - here.bytes : 0;
    if (unread > 1024 * 1024) rows.push(row({ name: t("folders.unread"), sub: t("folders.unreadAbout"), size: size(unread), kind: "off", note: h("div", { class: "bar" }, meter(unread / total)) }));
    page.list(trail.length ? crumbs : null, card(rows));
  };
  paint();
}

export function bigFiles(page) {
  paint = () => {
    if (!page.alive()) return;
    page.bar();
    if (waiting(page, t("files.title"), t("files.about"))) return;
    const files = data.scan.files.toSorted((a, b) => b.bytes - a.bytes);
    page.head(h("p", { class: "lede" }, t("files.found", { n: files.length }), "  ", link(t("scan.again"), start)));
    page.list(files.length ? card(files.map((f) => row({
      lead: check(`f:${f.path}`, picked.has(f.path), f.path, (v) => (v ? picked.add(f.path) : picked.delete(f.path), paint()), f.locked),
      name: baseName(f.path), tags: f.locked ? [tag(t("files.system"))] : [], sub: tidyPath(parentOf(f.path)), note: ago(f.modified), size: size(f.bytes), kind: f.locked ? "off" : "",
      title: f.path, tail: link(t("open"), () => reveal(f.path), { "data-key": `open:${f.path}` }),
    }))) : empty(t("files.none")));
    const chosen = files.filter((f) => picked.has(f.path));
    if (chosen.length) page.bar(h("span", {}, t("pick.count", { n: chosen.length, size: size(chosen.reduce((s, f) => s + f.bytes, 0)) })), h("div", { class: "push" }, button(t("pick.none"), () => (picked.clear(), paint())), button(t("del.button"), async () => {
      const gone = await removeItems(chosen.map((f) => ({ id: f.path, path: f.path, bytes: f.bytes })));
      data.scan.files = data.scan.files.filter((f) => !gone.has(f.path));
      gone.forEach((p) => picked.delete(p));
      paint();
    }, "main")));
  };
  paint();
}
