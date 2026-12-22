// Danh sách của màn Dọn dẹp: ba mức theo hậu quả khi xoá, trong mỗi mức gom theo loại.
import { reveal } from "../backend.js";
import { h } from "../dom.js";
import { ago, size } from "../format.js";
import { pick, t } from "../i18n.js";
import { card, check, chevron, link, row, section, tag } from "../ui.js";
import * as m from "./model.js";

const TIERS = ["safe", "rebuild", "review"];
const STALE = 30 * 86400;
const open = new Set();
let detail = null;

const nameOf = (it) => (it.id === "recycle-bin" ? t("group.bin") : pick(it.label));

function state(list) {
  const free = list.filter((i) => !m.isLocked(i));
  const n = free.filter((i) => i.checked).length;
  return n === 0 ? false : n === list.length ? true : "some";
}

function details(it) {
  const facts = [];
  if (it.inUse) facts.push(t("item.close", { app: it.inUse }));
  if (it.shared > m.SMALL) facts.push(t("item.shared", { size: size(it.shared) }));
  if (it.recent > m.SMALL) facts.push(t("item.recent", { size: size(it.recent) }));
  if (it.denied) facts.push(t("item.denied", { n: it.denied }));
  return h("div", { class: "detail" },
    it.id === "recycle-bin" ? h("p", {}, t("item.bin")) : h("p", {}, it.kind ? t("item.build", { tool: it.note }) : pick(it.note)),
    facts.map((f) => h("p", {}, f)),
    it.path && h("p", { class: "path" }, it.path, "  ", link(t("open"), () => reveal(m.folderOf(it)))));
}

function itemRow(it, repaint) {
  const locked = m.isLocked(it);
  const tags = [];
  if (it.kind) tags.push(tag(it.kind));
  if (locked) tags.push(tag(t("item.admin")));
  else if (it.inUse) tags.push(tag(t("item.inUse", { app: it.inUse }), "warn"));
  if (it.kind && it.modified) tags.push(tag(ago(it.modified)));
  const line = row({
    lead: check(`i:${it.id}`, it.checked && !locked, nameOf(it), (v) => m.setChecked([it], v), locked),
    name: nameOf(it), tags, size: size(it.bytes), kind: `child ${locked ? "off" : ""}`,
    onclick: () => ((detail = detail === it.id ? null : it.id), repaint()),
  });
  return detail === it.id ? [line, details(it)] : [line];
}

function groupRows(tier, group, list, repaint) {
  const key = `${tier}/${group}`;
  const visible = list.filter((i) => i.bytes >= m.SMALL);
  const isOpen = open.has(key);
  const names = [...new Set(visible.map((i) => nameOf(i).split(" — ")[0]))];
  const flip = () => (isOpen ? open.delete(key) : open.add(key), repaint());
  const line = row({
    lead: check(`g:${key}`, state(list), t(`group.${group}`), (v) => m.setChecked(list, v), list.every(m.isLocked)),
    name: t(`group.${group}`), sub: group === "bin" ? t("clean.binCount", { n: list[0].count }) : names.slice(0, 5).join(", ") + (names.length > 5 ? "…" : ""), size: size(m.sum(list)), kind: "group", onclick: flip,
    tail: h("button", { type: "button", class: "link", "data-key": `o:${key}`, "aria-expanded": String(isOpen), "aria-label": t("expand", { name: t(`group.${group}`) }), onclick: (e) => (e.stopPropagation(), flip()) }, chevron(isOpen)),
  });
  if (!isOpen) return h("div", {}, line);
  const stale = group === "build" ? list.filter((i) => i.modified && Date.now() / 1000 - i.modified > STALE) : [];
  const pickStale = stale.length > 0 && h("div", { class: "row child" }, link(t("clean.pickStale", { n: stale.length, size: size(m.sum(stale)) }), () => m.setChecked(stale, true)));
  const small = list.length - visible.length;
  return h("div", {}, line, pickStale, visible.map((i) => itemRow(i, repaint)), small > 0 && h("div", { class: "row child off" }, t("clean.small", { n: small })));
}

export function tiers(repaint) {
  const all = [...m.items.values()].filter((i) => i.bytes > 0);
  return TIERS.map((tier) => {
    const groups = Map.groupBy(all.filter((i) => i.tier === tier), (i) => i.group);
    const lists = [...groups].filter(([, l]) => m.sum(l) >= m.SMALL).map(([g, l]) => [g, l.sort((a, b) => b.bytes - a.bytes)]);
    if (!lists.length) return null;
    lists.sort((a, b) => m.sum(b[1]) - m.sum(a[1]));
    return section(t(`tier.${tier}`), t(`tier.${tier}About`), size(lists.reduce((s, [, l]) => s + m.sum(l), 0)), card(...lists.map(([g, l]) => groupRows(tier, g, l, repaint))));
  }).filter(Boolean);
}

