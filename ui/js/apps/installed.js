import { call, env, on } from "../backend.js";
import { confirmBox } from "../dialog.js";
import { h, onFrame } from "../dom.js";
import { ago, size } from "../format.js";
import { t } from "../i18n.js";
import { attempt, button, card, check, empty, link, progress, row, segmented, tag, toast } from "../ui.js";

const data = { running: false, loaded: false, list: [], query: "", sort: "size", system: false, busy: "" };
const picked = new Set();
let paint = () => {};
const repaint = onFrame(() => paint());

on("apps-list", (list) => {
  data.list = list;
  repaint();
});
on("app-size", (s) => {
  const a = data.list.find((x) => x.id === s.id);
  if (a) Object.assign(a, { bytes: s.bytes, measured: s.done });
  repaint();
});

async function load() {
  Object.assign(data, { running: true, loaded: true });
  picked.clear();
  paint();
  data.list = (await attempt(call("scan_apps"))) ?? data.list;
  data.running = false;
  paint();
}

const SORTS = {
  size: (a, b) => b.bytes - a.bytes,
  used: (a, b) => (a.last_used || a.installed) - (b.last_used || b.installed),
  name: (a, b) => a.name.localeCompare(b.name),
};

function lastUsed(a) {
  if (a.running) return t("apps.running");
  if (a.last_used) return t("apps.used", { ago: ago(a.last_used) });
  return a.usage_known && !a.system_component ? t("apps.never") : "";
}

/** Gỡ xong mà còn thư mục thì nói luôn, để người dùng qua "Còn sót" dọn nốt. */
async function uninstall(list) {
  const one = list.length === 1;
  const ok = await confirmBox({ title: one ? t("apps.askOne", { name: list[0].name }) : t("apps.askMany", { n: list.length }), lines: [t("apps.askNote"), ...(one ? [] : [list.map((a) => a.name).join(", ")])], action: t("apps.uninstall"), danger: true });
  if (!ok) return;
  data.busy = one ? list[0].name : t("apps.count", { n: list.length });
  paint();
  const results = one
    ? [{ id: list[0].id, ...(await attempt(call("uninstall_app", { id: list[0].id, preferQuiet: false }))) }]
    : (await attempt(call("batch_uninstall_apps", { ids: list.map((a) => a.id), preferQuiet: true }))) ?? [];
  data.busy = "";
  const gone = results.filter((r) => r.gone);
  data.list = data.list.filter((a) => !gone.some((r) => r.id === a.id));
  gone.forEach((r) => picked.delete(r.id));
  if (gone.length) toast(t(gone.some((r) => r.leftover_dir) ? "apps.goneLeft" : "apps.gone", { n: gone.length }));
  paint();
}

async function dropDead(a) {
  const ok = await confirmBox({ title: t("apps.askDead", { name: a.name }), lines: [t("apps.deadNote")], action: t("apps.removeEntry") });
  if (!ok) return;
  const r = await attempt(call("remove_dead_app", { id: a.id, deleteFolder: false }));
  if (r?.gone) data.list = data.list.filter((x) => x.id !== a.id);
  paint();
}

function appRow(a) {
  const tags = [];
  if (a.dead) tags.push(tag(t("apps.dead"), "bad"));
  if (a.kind === "store") tags.push(tag("Store"));
  const locked = a.dead && a.needs_admin && !env.elevated;
  return row({
    lead: check(`a:${a.id}`, picked.has(a.id), a.name, (v) => (v ? picked.add(a.id) : picked.delete(a.id), paint()), a.dead),
    name: a.name, tags, sub: [a.publisher, a.version].filter(Boolean).join(" · "), note: lastUsed(a), size: a.bytes ? size(a.bytes) : a.measured ? "—" : "",
    tail: a.dead ? button(t("apps.removeEntry"), () => dropDead(a), "small", { disabled: locked || !!data.busy, title: locked ? t("item.admin") : undefined }) : button(t("apps.uninstall"), () => uninstall([a]), "small", { disabled: !!data.busy, "data-key": `un:${a.id}` }),
  });
}

export function installed(page) {
  const search = h("input", { class: "field search", type: "search", placeholder: t("apps.search"), "aria-label": t("apps.search"), "data-key": "app-search", value: data.query, oninput: (e) => ((data.query = e.target.value), paint()) });
  paint = () => {
    if (!page.alive()) return;
    const q = data.query.trim().toLowerCase();
    const list = data.list.filter((a) => (data.system || !a.system_component) && `${a.name} ${a.publisher}`.toLowerCase().includes(q)).sort(SORTS[data.sort]);
    page.head(h("div", { class: "title-row" }, search, segmented([["size", t("sort.size")], ["used", t("sort.used")], ["name", t("sort.name")]], data.sort, (v) => ((data.sort = v), paint()), t("sort.label")),
      h("div", { class: "push" }, link(t(data.system ? "apps.hideSystem" : "apps.showSystem"), () => ((data.system = !data.system), paint())))),
      data.busy ? h("p", { class: "lede" }, t("apps.uninstalling", { name: data.busy })) : null, (data.running || data.busy) && progress());
    page.list(list.length ? card(list.map(appRow)) : !data.running && empty(t("apps.none")));
    const chosen = data.list.filter((a) => picked.has(a.id));
    if (chosen.length) page.bar(h("span", {}, t("pick.count", { n: chosen.length, size: size(chosen.reduce((s, a) => s + a.bytes, 0)) })), h("div", { class: "push" }, button(t("pick.none"), () => (picked.clear(), paint())), button(t("apps.uninstallMany", { n: chosen.length }), () => uninstall(chosen), "main", { disabled: !!data.busy })));
    else page.bar();
  };
  paint();
  if (!data.loaded) load();
}
