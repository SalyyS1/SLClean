import { call } from "../backend.js";
import { confirmBox } from "../dialog.js";
import { h } from "../dom.js";
import { number, size, tidyPath } from "../format.js";
import { t } from "../i18n.js";
import { attempt, button, card, meter, row, section, tag, toast } from "../ui.js";

const data = { stats: null, list: [], busy: false };
let paint = () => {};
let timer = 0;

async function refresh() {
  const [stats, list] = await Promise.all([attempt(call("memory_stats")), attempt(call("list_top_processes", { limit: 20 }))]);
  data.stats = stats ?? data.stats;
  data.list = list ?? data.list;
  paint();
}

async function trim() {
  data.busy = true;
  paint();
  const r = await attempt(call("reduce_memory", { purgeStandby: true }));
  data.busy = false;
  if (r) toast(t("mem.trimmed", { size: size(r.freed_bytes) }));
  refresh();
}

async function end(p) {
  if (!(await confirmBox({ title: t("mem.askEnd", { name: p.name }), lines: [t("mem.endNote")], action: t("mem.end"), danger: true }))) return;
  await attempt(call("terminate_process", { pid: p.pid }));
  refresh();
}

export function memory(page) {
  paint = () => {
    if (!page.alive()) return;
    const s = data.stats;
    page.head(h("p", { class: "lede" }, t("mem.lede")));
    page.list(
      s && h("div", { class: "section" },
        h("div", { class: "stats" },
          h("div", {}, h("strong", {}, size(s.used_phys_bytes)), h("span", {}, t("mem.used", { total: size(s.total_phys_bytes) }))),
          h("div", {}, h("strong", {}, size(s.avail_phys_bytes)), h("span", {}, t("mem.free")))),
        meter(s.used_pct / 100, s.used_pct > 88, true),
        h("div", { class: "quiet" }, button(t("mem.trim"), trim, "", { disabled: data.busy, "data-key": "trim" }))),
      section(t("mem.top"), "", null, card(data.list.map((p) => row({
        name: p.name, tags: p.protected_system ? [tag("Windows")] : [], sub: tidyPath(p.exe_path), note: p.cpu_pct >= 1 ? `CPU ${number(p.cpu_pct)}%` : "", size: size(p.memory_bytes),
        tail: button(t("mem.end"), () => end(p), "small", { disabled: p.protected_system, "data-key": `end:${p.pid}` }),
      })))));
  };
  paint();
  refresh();
  clearInterval(timer);
  timer = setInterval(() => (page.alive() ? !document.hidden && refresh() : clearInterval(timer)), 5000);
}
