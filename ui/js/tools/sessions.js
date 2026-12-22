// Phiên làm việc của Claude Code, Codex, Gemini…: xem lại, ghi chú, ghim, dọn phiên cũ.
import { call, reveal } from "../backend.js";
import { confirmDelete, openDialog } from "../dialog.js";
import { h } from "../dom.js";
import { ago, size, tidyPath } from "../format.js";
import { t } from "../i18n.js";
import { attempt, button, card, check, chevron, empty, link, progress, row, segmented, tag, toast } from "../ui.js";

const PAGE = 60;
const data = { loaded: false, running: false, report: null, query: "", filter: "all", limit: PAGE };
const picked = new Set();
let detail = null;
let paint = () => {};

async function load() {
  Object.assign(data, { loaded: true, running: true });
  picked.clear();
  paint();
  data.report = (await attempt(call("scan_ai_sessions", { roots: [] }))) ?? data.report;
  data.running = false;
  paint();
}

const old = (s) => (s.status === "abandoned" || s.status === "orphaned") && !s.pinned_keep;

function visible() {
  const q = data.query.trim().toLowerCase();
  return (data.report?.sessions ?? []).filter((s) => (data.filter === "all" || (data.filter === "old" ? old(s) : s.pinned_keep || s.user_note)) &&
    `${s.title} ${s.summary} ${s.workspace ?? ""} ${s.agent_label} ${s.user_note} ${s.user_tags.join(" ")}`.toLowerCase().includes(q));
}

async function editNote(s) {
  const answer = await openDialog((close) => {
    const note = h("textarea", { class: "field", rows: "4", "aria-label": t("ses.note") }, s.user_note);
    const tags = h("input", { class: "field", placeholder: t("ses.tags"), "aria-label": t("ses.tags"), value: s.user_tags.join(", ") });
    const pin = check("pin", s.pinned_keep, t("ses.pin"), () => {});
    return [h("h2", {}, t("ses.note")), h("p", {}, s.title), note, tags, h("p", {}, h("label", { class: "title-row" }, pin, t("ses.pin"))),
      h("div", { class: "buttons" }, button(t("cancel"), () => close()), button(t("save"), () => close({ note: note.value.trim(), tags: tags.value.split(",").map((x) => x.trim()).filter(Boolean), pinnedKeep: pin.checked }), "main"))];
  });
  if (!answer) return;
  const cleared = !answer.note && !answer.tags.length && !answer.pinnedKeep;
  const saved = await attempt((cleared ? call("delete_ai_session_note", { sessionId: s.id }) : call("save_ai_session_note", { sessionId: s.id, ...answer })).then(() => true));
  if (saved) Object.assign(s, { user_note: answer.note, user_tags: answer.tags, pinned_keep: answer.pinnedKeep });
  paint();
}

async function removeSessions(list) {
  const answer = await confirmDelete({ title: t("ses.ask", { n: list.length, size: size(list.reduce((s, x) => s + x.bytes, 0)) }), lines: [t("ses.askNote")], list: list.map((s) => [s.title, size(s.bytes)]), action: t("del.action"), toTrash: true });
  if (!answer) return;
  const results = (await attempt(call("clean", { items: list.map((s) => ({ id: s.id, paths: s.paths, keep_root: false })), toTrash: answer.toTrash }))) ?? [];
  const gone = new Set(results.filter((r) => !r.error).map((r) => r.id));
  data.report.sessions = data.report.sessions.filter((s) => !gone.has(s.id));
  gone.forEach((id) => picked.delete(id));
  const excluded = results.filter((r) => r.error === "excluded").length;
  toast(excluded ? t("del.excluded", { n: excluded }) : t(answer.toTrash ? "del.trashed" : "del.done", { size: size(results.reduce((s, r) => s + r.freed, 0)) }));
  paint();
}

async function copyReport() {
  const html = await attempt(call("export_ai_sessions_html", { roots: [] }));
  if (html && (await attempt(navigator.clipboard.writeText(html).then(() => true)))) toast(t("report.copied"));
}

function sessionRow(s) {
  const tags = [tag(s.agent_label), s.pinned_keep && tag(t("ses.pinned"), "good"), s.status === "orphaned" && tag(t("ses.orphaned"), "warn")].filter(Boolean);
  const line = row({
    lead: check(`s:${s.id}`, picked.has(s.id), s.title, (v) => (v ? picked.add(s.id) : picked.delete(s.id), paint()), s.pinned_keep),
    name: s.title, tags, sub: s.user_note || (s.workspace ? tidyPath(s.workspace) : s.summary), note: ago(s.last_active_at), size: size(s.bytes),
    onclick: () => ((detail = detail === s.id ? null : s.id), paint()),
  });
  if (detail !== s.id) return line;
  const parts = [s.summary, s.last_prompt && t("ses.last", { text: s.last_prompt })].filter(Boolean);
  return [line, h("div", { class: "detail" }, parts.map((x) => h("p", {}, x)), h("p", { class: "path" }, s.primary_path), h("p", {}, link(t("ses.edit"), () => editNote(s)), "   ", link(t("open"), () => reveal(s.primary_path))))];
}

export function sessions(page) {
  const search = h("input", { class: "field search", type: "search", placeholder: t("ses.search"), "aria-label": t("ses.search"), "data-key": "ses-search", value: data.query, oninput: (e) => (Object.assign(data, { query: e.target.value, limit: PAGE }), paint()) });
  paint = () => {
    if (!page.alive()) return;
    const list = visible();
    const oldOnes = list.filter(old);
    page.head(h("div", { class: "title-row" }, search, segmented([["all", t("ses.all")], ["old", t("ses.old")], ["noted", t("ses.noted")]], data.filter, (v) => (Object.assign(data, { filter: v, limit: PAGE }), paint()), t("ses.show")),
      h("div", { class: "push" }, oldOnes.length > 0 && data.filter === "old" && link(t("ses.pickOld", { n: oldOnes.length }), () => (oldOnes.forEach((s) => picked.add(s.id)), paint())), data.report && link(t("report.copy"), copyReport))), data.running && progress());
    const more = list.length > data.limit && row({ name: t("left.more", { n: list.length - data.limit }), kind: "off", tail: chevron(false), onclick: () => ((data.limit += PAGE), paint()) });
    page.list(list.length ? [h("p", { class: "quiet" }, t("ses.count", { n: list.length, size: size(list.reduce((s, x) => s + x.bytes, 0)) })), h("div", { class: "section" }, card(list.slice(0, data.limit).map(sessionRow), more))] : !data.running && empty(t("ses.none")));
    const chosen = (data.report?.sessions ?? []).filter((s) => picked.has(s.id));
    if (chosen.length) page.bar(h("span", {}, t("pick.count", { n: chosen.length, size: size(chosen.reduce((s, x) => s + x.bytes, 0)) })), h("div", { class: "push" }, button(t("pick.none"), () => (picked.clear(), paint())), button(t("del.button"), () => removeSessions(chosen), "main")));
    else page.bar();
  };
  paint();
  if (!data.loaded) load();
}
