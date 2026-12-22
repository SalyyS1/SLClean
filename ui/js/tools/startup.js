import { call, env, reveal } from "../backend.js";
import { confirmBox } from "../dialog.js";
import { h } from "../dom.js";
import { ago, tidyPath } from "../format.js";
import { t } from "../i18n.js";
import { attempt, button, card, empty, link, progress, row, section, tag, toast, toggle } from "../ui.js";

const data = { loaded: false, running: false, list: [], system: false };
let paint = () => {};

async function load() {
  Object.assign(data, { loaded: true, running: true });
  paint();
  data.list = (await attempt(call("scan_startup"))) ?? data.list;
  data.running = false;
  paint();
}

async function flip(e, on) {
  const ok = (await attempt(call("set_startup_enabled", { id: e.id, enabled: on }).then(() => true))) ?? false;
  if (ok) e.enabled = on;
  paint();
}

async function removeBroken(e) {
  if (!(await confirmBox({ title: t("start.askRemove", { name: e.name }), lines: [t("start.brokenNote"), e.command], action: t("start.remove") }))) return;
  if (await attempt(call("remove_startup_entry", { id: e.id }).then(() => true))) data.list = data.list.filter((x) => x !== e);
  paint();
}

/** Báo cáo HTML dán được vào ticket hay email. */
async function copyReport() {
  const html = await attempt(call("render_startup_audit_html_text", { entries: data.list }));
  if (html && (await attempt(navigator.clipboard.writeText(html).then(() => true)))) toast(t("report.copied"));
}

function entryRow(e) {
  const locked = e.needs_admin && !env.elevated;
  const tags = [e.broken && tag(t("start.broken"), "bad"), e.running && tag(t("start.running")), locked && tag(t("item.admin"))].filter(Boolean);
  return row({
    name: e.name, tags, sub: tidyPath(e.command), title: e.command, note: e.last_used ? t("apps.used", { ago: ago(e.last_used) }) : "",
    tail: [e.target && !e.broken && link(t("open"), () => reveal(e.target), { "data-key": `open:${e.id}` }), e.broken ? button(t("start.remove"), () => removeBroken(e), "small", { disabled: locked }) : toggle(`s:${e.id}`, e.enabled, e.name, (v) => flip(e, v), locked)],
  });
}

export function startup(page) {
  paint = () => {
    if (!page.alive()) return;
    const mine = data.list.filter((e) => !e.system);
    const system = data.list.filter((e) => e.system);
    page.head(h("p", { class: "lede" }, t("start.lede"), "  ", data.list.length > 0 && link(t("report.copy"), copyReport)), data.running && progress());
    page.list(mine.length ? section(t("start.apps"), t("start.on", { n: mine.filter((e) => e.enabled).length, total: mine.length }), null, card(mine.map(entryRow))) : !data.running && empty(t("start.none")),
      system.length ? section(t("start.windows"), t("start.windowsAbout"), null, data.system ? card(system.map(entryRow)) : link(t("show.n", { n: system.length }), () => ((data.system = true), paint()))) : null);
  };
  paint();
  if (!data.loaded) load();
}
