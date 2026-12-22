// File trùng: mỗi nhóm luôn phải còn ít nhất một bản.
import { call, on, reveal } from "../backend.js";
import { h, onFrame } from "../dom.js";
import { ago, baseName, parentOf, size, tidyPath } from "../format.js";
import { t } from "../i18n.js";
import { removeItems } from "../remove-items.js";
import { attempt, button, card, check, empty, link, progress, row, section } from "../ui.js";

const data = { running: false, done: false, groups: [] };
const picked = new Set();
let paint = () => {};
const repaint = onFrame(() => paint());

on("dup-group", (g) => {
  if (!data.running) return;
  data.groups.push(g);
  repaint();
});

async function start() {
  Object.assign(data, { running: true, done: false, groups: [] });
  picked.clear();
  paint();
  const res = await attempt(call("scan_duplicates", { minSize: 10 * 1024 * 1024 }));
  Object.assign(data, { running: false, done: !!res, groups: res?.groups ?? data.groups });
  paint();
}

/** Giữ bản cũ nhất của mỗi nhóm (thường là bản gốc), chọn phần còn lại. */
function pickCopies() {
  for (const g of data.groups) {
    const [, ...rest] = g.files.toSorted((a, b) => a.modified - b.modified);
    rest.forEach((f) => picked.add(f.path));
    picked.delete(g.files.toSorted((a, b) => a.modified - b.modified)[0].path);
  }
  paint();
}

function groupCard(g) {
  const left = g.files.filter((f) => !picked.has(f.path)).length;
  return section(baseName(g.files[0].path), t("dupes.copies", { n: g.files.length, size: size(g.bytes) }), t("dupes.wasted", { size: size(g.wasted) }),
    card(g.files.map((f) => row({
      lead: check(`d:${f.path}`, picked.has(f.path), f.path, (v) => (v ? picked.add(f.path) : picked.delete(f.path), paint()), !picked.has(f.path) && left === 1),
      name: baseName(f.path), sub: tidyPath(parentOf(f.path)), note: ago(f.modified), title: f.path,
      tail: link(t("open"), () => reveal(f.path), { "data-key": `open:${f.path}` }),
    }))));
}

export function duplicates(page) {
  paint = () => {
    if (!page.alive()) return;
    page.bar();
    if (!data.running && !data.done) {
      page.head();
      page.list(empty(t("dupes.title"), t("dupes.about"), button(t("dupes.scan"), start, "main")));
      return;
    }
    const wasted = data.groups.reduce((s, g) => s + g.wasted, 0);
    const found = t("dupes.found", { n: data.groups.length, size: size(wasted) });
    page.head(h("p", { class: "lede" }, found, "  ", data.running ? link(t("scan.stop"), () => call("cancel_scan")) : data.groups.length ? link(t("dupes.pick"), pickCopies) : link(t("scan.again"), start)), data.running && progress());
    page.list(data.groups.length ? data.groups.toSorted((a, b) => b.wasted - a.wasted).map(groupCard) : !data.running && empty(t("dupes.none")));
    const chosen = data.groups.flatMap((g) => g.files.filter((f) => picked.has(f.path)).map((f) => ({ id: f.path, path: f.path, bytes: g.bytes })));
    if (chosen.length && !data.running) page.bar(h("span", {}, t("pick.count", { n: chosen.length, size: size(chosen.reduce((s, f) => s + f.bytes, 0)) })), h("div", { class: "push" }, button(t("pick.none"), () => (picked.clear(), paint())), button(t("del.button"), async () => {
      const gone = await removeItems(chosen);
      for (const g of data.groups) {
        g.files = g.files.filter((f) => !gone.has(f.path));
        g.wasted = g.bytes * Math.max(0, g.files.length - 1);
      }
      data.groups = data.groups.filter((g) => g.files.length > 1);
      gone.forEach((p) => picked.delete(p));
      paint();
    }, "main")));
  };
  paint();
}
