// Nhật ký: đã dọn được gì, và giữa hai lần quét thứ gì phình ra.
import { call } from "./backend.js";
import { h } from "./dom.js";
import { number, size, when } from "./format.js";
import { pick, t } from "./i18n.js";
import { frame, titleRow } from "./screen.js";
import { attempt, button, card, chevron, empty, link, row, section, tag, toast } from "./ui.js";
import { items } from "./clean/model.js";

const signed = (n) => `${n > 0 ? "+" : "−"}${size(Math.abs(n))}`;
const nameOf = (id) => {
  const it = items.get(id);
  return it?.label ? pick(it.label) : id.replace(/^(artifact|left|f):/, "");
};

async function exportReport(format, busy) {
  const folder = await attempt(call("pick_folder", { title: t("log.pickFolder") }));
  if (!folder) return;
  busy(true);
  const path = `${folder.replace(/\\$/, "")}\\slclean-report.${format}`;
  const saved = await attempt(call("export_audit_report", { format, path }));
  busy(false);
  if (saved) toast(t("log.saved", { path: saved }));
}

async function copyDigest() {
  const html = await attempt(call("render_digest_html_text"));
  if (html && (await attempt(navigator.clipboard.writeText(html).then(() => true)))) toast(t("report.copied"));
}

function runRow(run, open, flip) {
  const line = row({
    name: when(run.timestamp), tags: [tag(run.to_trash ? t("del.trash") : t("del.direct")), run.total_skipped > 0 && tag(t("log.skipped", { n: number(run.total_skipped) }), "warn")].filter(Boolean),
    sub: run.items.map((i) => nameOf(i.id)).slice(0, 4).join(", "), size: size(run.total_freed), onclick: flip, tail: chevron(open),
  });
  return open ? [line, h("div", { class: "detail" }, run.items.map((i) => h("p", {}, `${nameOf(i.id)}: ${size(i.freed)}`)))] : line;
}

export async function showLog(stage) {
  const page = frame(stage);
  const state = { summary: null, runs: [], snaps: [], diff: null, open: null, busy: false };
  const paint = () => {
    const s = state.summary;
    const busy = (v) => ((state.busy = v), paint());
    page.head(titleRow(t("nav.log"), button(t("log.html"), () => exportReport("html", busy), "small", { disabled: state.busy }), button(t("log.csv"), () => exportReport("csv", busy), "small", { disabled: state.busy }), button(t("log.digest"), copyDigest, "small")),
      state.busy && h("p", { class: "lede" }, t("log.exporting")));
    const d = state.diff;
    page.list(
      s?.total_runs > 0 && h("div", { class: "stats" }, h("div", {}, h("strong", {}, size(s.lifetime_freed_bytes)), h("span", {}, t("log.total"))), h("div", {}, h("strong", {}, number(s.total_runs)), h("span", {}, t("log.runs")))),
      d && section(t("log.changed"), t("log.between", { from: when(d.from), to: when(d.to) }), signed(d.total_delta), card(d.changes.slice(0, 12).map((c) => row({ name: pick(c), size: h("span", { class: c.delta > 0 ? "up" : "down" }, signed(c.delta)), note: c.after ? size(c.after) : t("log.gone") })))),
      state.runs.length ? section(t("log.history"), "", null, card(state.runs.slice(0, 40).map((r) => runRow(r, state.open === r.run_id, () => ((state.open = state.open === r.run_id ? null : r.run_id), paint())))))
        : s && empty(t("log.none"), t("log.noneNote")),
      state.snaps.length > 2 && h("p", { class: "quiet" }, link(t("log.oldest"), () => compare(state.snaps.at(-1).at, state.snaps[0].at))));
  };
  const compare = async (from, to) => {
    const d = await attempt(call("history_diff", { from, to }));
    if (d) state.diff = { ...d, changes: d.changes.filter((c) => Math.abs(c.delta) > 1024 * 1024).sort((a, b) => Math.abs(b.delta) - Math.abs(a.delta)) };
    paint();
  };
  paint();
  const [summary, ledger, snaps] = await Promise.all([attempt(call("clean_ledger_summary")), attempt(call("list_clean_ledger")), attempt(call("history_list"))]);
  Object.assign(state, { summary, runs: (ledger?.runs ?? []).toSorted((a, b) => b.timestamp - a.timestamp), snaps: (snaps ?? []).toSorted((a, b) => b.at - a.at) });
  paint();
  if (state.snaps.length > 1) compare(state.snaps[1].at, state.snaps[0].at);
}
