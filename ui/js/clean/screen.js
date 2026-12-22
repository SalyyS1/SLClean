// Màn chính: một con số, một nút, và danh sách để ai muốn thì xem kỹ.
import { call, env } from "../backend.js";
import { confirmDelete } from "../dialog.js";
import { h, onFrame } from "../dom.js";
import { size, sizeParts } from "../format.js";
import { pick, t } from "../i18n.js";
import { frame } from "../screen.js";
import { attempt, button, errorText, link, meter, progress } from "../ui.js";
import * as m from "./model.js";
import { tiers } from "./list.js";

let area = null;
let stageEl = null;

export function start() {
  m.listen();
  m.runScan();
}

export function show(stage) {
  stageEl = stage;
  area = frame(stage);
  paint();
}

const shown = () => area && stageEl.contains(document.getElementById("clean-hero"));
const repaint = onFrame(() => shown() && paint());
m.onChange(repaint);

function driveMeters() {
  return h("div", { class: "drives" }, m.drives.list.map((d) => {
    const used = d.total ? 1 - d.free / d.total : 0;
    const wanted = (env.settings.free_space_budget_gb ?? 0) * 1024 ** 3;
    const low = d.free < wanted;
    return h("div", { class: "drive" }, h("b", {}, d.mount), h("span", {}, t("drive.free", { free: size(d.free), total: size(d.total) })), meter(used, low || used > 0.9), low && h("span", { class: "tag warn", vars: { "grid-column": "1 / -1" } }, t("drive.low", { size: size(wanted) })));
  }));
}

function actions(list) {
  const { scan } = m;
  if (scan.cleaning) return [h("span", {}, t("clean.cleaning", { done: scan.cleaning.done, total: scan.cleaning.total }))];
  const go = button(list.length ? t("clean.go", { size: size(m.sum(list)) }) : t("clean.goNone"), askAndClean, "main", { disabled: !list.length || scan.running, "data-key": "go" });
  if (scan.running) return [go, link(t("scan.stop"), m.stopScan), h("span", { class: "tag" }, scan.done < scan.total || !scan.total ? t("clean.measuring", { done: scan.done, total: scan.total }) : t("clean.projects"))];
  return [go, link(t("scan.again"), m.runScan)];
}

function hero() {
  const { scan } = m;
  const list = m.chosen();
  const [num, unit] = sizeParts(scan.cleaning ? scan.cleaning.freed : m.sum(list));
  const what = scan.cleaning ? t("clean.freed") : scan.running ? t("clean.found") : t("clean.selected", { n: list.length });
  return [
    h("div", { class: "hero", id: "clean-hero" },
      h("div", {}, h("p", { class: "what" }, what), h("p", { class: "total" }, num, h("small", {}, unit)), h("div", { class: "acts" }, actions(list))),
      driveMeters()),
    scan.cleaning ? progress(scan.cleaning.total ? scan.cleaning.done / scan.cleaning.total : undefined)
      : scan.running ? progress(scan.total && scan.done < scan.total ? scan.done / scan.total : undefined) : null,
  ];
}

/** Kết quả vừa dọn: nói thật ổ trống thêm bao nhiêu và vì sao có mục chưa hết. */
function resultNotice() {
  const r = m.last.result;
  if (!r) return null;
  const lines = [h("p", {}, r.toTrash ? t("done.trashed", { size: size(r.freed) }) : t("done.freed", { size: size(r.freed) }))];
  for (const d of r.drives) lines.push(h("p", { class: "sub" }, t("done.drive", { mount: d.mount, before: size(d.before), after: size(d.after) })));
  const kept = r.stuck.filter((s) => s.error === "excluded");
  if (kept.length) lines.push(h("p", { class: "sub" }, t("del.excluded", { n: kept.length })));
  const stuck = r.stuck.filter((s) => s.error !== "excluded");
  if (stuck.length) {
    const names = stuck.slice(0, 3).map((s) => pick(s.item.label)).join(", ");
    lines.push(h("p", { class: "sub" }, t("done.stuck", { n: stuck.length, names })));
  }
  if (r.error) lines.push(h("p", { class: "sub" }, errorText(r.error)));
  return h("div", { class: "notice" }, h("div", { class: "body" }, lines), button(t("ok"), () => ((m.last.result = null), m.touch()), "small"));
}

function adminNotice() {
  const bytes = m.lockedBytes();
  if (env.elevated || bytes < m.SMALL * 50) return null;
  return h("div", { class: "notice" },
    h("div", { class: "body" }, h("p", {}, t("admin.title", { size: size(bytes) })), h("p", { class: "sub" }, t("admin.why"))),
    button(t("admin.unlock"), () => attempt(call("relaunch_as_admin")), "small"));
}

let resultSeen = null;

function paint() {
  area.head(hero());
  const groups = tiers(paint);
  const nothing = !m.scan.running && !groups.length;
  area.list(resultNotice(), adminNotice(), ...(nothing ? [h("div", { class: "empty" }, h("h2", {}, t("clean.emptyTitle")), h("p", {}, t("clean.empty")))] : groups));
  // Kết quả nằm trên cùng; đưa người dùng tới đó đúng một lần.
  if (m.last.result && m.last.result !== resultSeen) area.top();
  resultSeen = m.last.result;
}

async function askAndClean() {
  const list = m.chosen().sort((a, b) => b.bytes - a.bytes);
  const open = [...new Set(list.map((i) => i.inUse).filter(Boolean))];
  const lines = [];
  if (open.length) lines.push(t("ask.close", { apps: open.join(", ") }));
  if (list.some((i) => i.tier === "review")) lines.push(t("ask.review"));
  if (list.some((i) => i.id === "recycle-bin")) lines.push(t("ask.bin"));
  const answer = await confirmDelete({
    title: t("ask.title", { size: size(m.sum(list)) }),
    lines,
    list: list.map((i) => [i.id === "recycle-bin" ? t("group.bin") : i.kind ? `${i.label} · ${i.kind}` : pick(i.label), size(i.bytes)]),
    action: t("ask.go"),
    toTrash: !!env.settings.to_trash,
  });
  if (answer) m.cleanChosen(answer.toTrash);
}

