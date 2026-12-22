import { call, env } from "../backend.js";
import { confirmBox } from "../dialog.js";
import { h } from "../dom.js";
import { pick, t } from "../i18n.js";
import { attempt, button, card, row, section, tag, toast, toggle } from "../ui.js";

const ACTIONS = ["flush_dns", "restart_explorer", "high_perf_power"];
let list = [];
let paint = () => {};

async function flip(tweak, on) {
  const next = await attempt(call("set_system_tweak", { id: tweak.id, enabled: on }));
  if (next) Object.assign(tweak, next);
  paint();
}

async function run(action) {
  if (action === "restart_explorer" && !(await confirmBox({ title: t("act.restart_explorer"), lines: [t("act.restart_explorerNote")], action: t("act.run") }))) return;
  if ((await attempt(call("run_maintenance_action", { action }))) !== undefined) toast(t("act.done", { name: t(`act.${action}`) }));
}

export function tweaks(page) {
  paint = () => {
    if (!page.alive()) return;
    page.head(h("p", { class: "lede" }, t("tweak.lede")));
    const groups = [...Map.groupBy(list, (x) => x.category)];
    page.list(
      groups.map(([category, items]) => section(t(`tweak.${category}`), "", null, card(items.map((x) => row({
        name: pick(x.title), sub: pick(x.note), title: pick(x.note), tags: [x.recommended && tag(t("tweak.recommended"), "good"), x.needs_admin && !env.elevated && tag(t("item.admin"))].filter(Boolean),
        tail: toggle(`t:${x.id}`, x.enabled, pick(x.title), (v) => flip(x, v), x.needs_admin && !env.elevated),
      }))))),
      section(t("act.title"), "", null, card(ACTIONS.map((a) => row({ name: t(`act.${a}`), sub: t(`act.${a}Note`), tail: button(t("act.run"), () => run(a), "small", { "data-key": `act:${a}` }) })))));
  };
  paint();
  attempt(call("list_system_tweaks")).then((r) => ((list = r ?? list), paint()));
}
