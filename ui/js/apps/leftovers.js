// Còn sót: thư mục của app đã gỡ, đồ thử nghiệm AI bỏ lại, thư mục rỗng và liên kết hỏng.
import { call, env, on, reveal } from "../backend.js";
import { h, onFrame } from "../dom.js";
import { ago, baseName, parentOf, size, tidyPath } from "../format.js";
import { language, pick, t } from "../i18n.js";
import { removeItems } from "../remove-items.js";
import { attempt, button, card, check, chevron, empty, link, progress, row, section, tag } from "../ui.js";

const data = { running: false, roots: -1, list: [] };
const picked = new Set();
const open = new Set();
let detail = null;
let paint = () => {};
const repaint = onFrame(() => paint());

const SAFE = "safe_delete";
const active = (it) => it.kind === "app" && it.verdict !== SAFE && Date.now() / 1000 - it.modified < 3 * 86400;
const fromApp = (l) => ({ id: l.id, kind: "app", path: l.path, bytes: 0, verdict: l.verdict, why: pick(l.reason) || pick(l.note), modified: l.modified, admin: l.needs_admin });
const fromAi = (f) => ({ id: f.id, kind: "ai", path: f.path, bytes: f.bytes, verdict: f.verdict, why: [f[`reason_${language()}`], f[`impact_${language()}`]].filter(Boolean).join(" "), modified: f.modified, dirty: f.git_dirty });
const fromHygiene = (f) => ({ id: `hyg:${f.path}`, kind: "empty", path: f.path, bytes: 0, verdict: SAFE, why: f.detail });

on("leftovers-list", (list) => {
  data.list = [...data.list.filter((x) => x.kind !== "app"), ...list.map(fromApp)];
  repaint();
});
on("leftover-size", (s) => {
  const it = data.list.find((x) => x.id === s.id);
  if (it) it.bytes = s.bytes;
  repaint();
});

async function load() {
  Object.assign(data, { running: true, roots: env.rootsVersion, list: [] });
  picked.clear();
  paint();
  await Promise.all([
    attempt(call("scan_leftovers")),
    attempt(call("scan_ai_junk", { roots: [] })).then((r) => r && data.list.push(...r.findings.filter((f) => f.verdict !== "keep").map(fromAi))),
    attempt(call("scan_hygiene", { roots: [] })).then((r) => r && data.list.push(...r.findings.map(fromHygiene))),
  ]);
  data.running = false;
  paint();
}

function itemRow(it) {
  const locked = it.admin && !env.elevated;
  const tags = [it.verdict === SAFE ? tag(t("left.safe"), "good") : active(it) ? tag(t("left.active"), "bad") : tag(t("left.review"), "warn")];
  if (locked) tags.push(tag(t("item.admin")));
  if (it.dirty) tags.push(tag(t("left.dirty"), "bad"));
  const line = row({
    lead: check(`l:${it.id}`, picked.has(it.id), it.path, (v) => (v ? picked.add(it.id) : picked.delete(it.id), paint()), locked),
    name: baseName(it.path), tags, sub: tidyPath(parentOf(it.path)), note: ago(it.modified), size: it.kind === "empty" ? "" : size(it.bytes),
    onclick: () => ((detail = detail === it.id ? null : it.id), paint()),
  });
  return detail !== it.id ? line : [line, h("div", { class: "detail" }, h("p", {}, active(it) ? t("left.activeWhy") : it.why), h("p", { class: "path" }, it.path, "  ", link(t("open"), () => reveal(it.path))))];
}

const FIRST = 8;
function block(kind) {
  const list = data.list.filter((x) => x.kind === kind).sort((a, b) => active(a) - active(b) || b.bytes - a.bytes);
  if (!list.length) return null;
  const all = open.has(kind) || list.length <= FIRST + 2;
  const shown = all ? list : list.slice(0, FIRST);
  const more = !all && row({ name: t("left.more", { n: list.length - FIRST }), kind: "off", tail: chevron(false), onclick: () => (open.add(kind), paint()) });
  return section(t(`left.${kind}`), t(`left.${kind}About`), kind === "empty" ? String(list.length) : size(list.reduce((s, x) => s + x.bytes, 0)), card(shown.map(itemRow), more));
}

export function leftovers(page) {
  paint = () => {
    if (!page.alive()) return;
    const safe = data.list.filter((x) => x.verdict === SAFE && !(x.admin && !env.elevated));
    page.head(h("p", { class: "lede" }, t("left.lede"), "  ", data.running ? null : safe.length ? link(t("left.pickSafe", { n: safe.length }), () => (safe.forEach((x) => picked.add(x.id)), paint())) : link(t("scan.again"), load)), data.running && progress());
    const blocks = ["app", "ai", "empty"].map(block).filter(Boolean);
    page.list(blocks.length ? blocks : !data.running && empty(t("left.none")));
    const chosen = data.list.filter((x) => picked.has(x.id));
    if (chosen.length) page.bar(h("span", {}, t("pick.count", { n: chosen.length, size: size(chosen.reduce((s, x) => s + x.bytes, 0)) })), h("div", { class: "push" }, button(t("pick.none"), () => (picked.clear(), paint())), button(t("del.button"), async () => {
      const gone = await removeItems(chosen);
      data.list = data.list.filter((x) => !gone.has(x.id));
      gone.forEach((id) => picked.delete(id));
      paint();
    }, "main")));
    else page.bar();
  };
  paint();
  if (data.roots !== env.rootsVersion && !data.running) load();
}
