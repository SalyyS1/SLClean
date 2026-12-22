import { call } from "../backend.js";
import { h } from "../dom.js";
import { t } from "../i18n.js";
import { attempt, button, card, empty, link, progress, row, toast } from "../ui.js";

const data = { running: false, loaded: false, list: [], busy: "" };
let paint = () => {};

async function load() {
  Object.assign(data, { running: true, loaded: true });
  paint();
  data.list = (await attempt(call("scan_winget_upgrades"))) ?? [];
  data.running = false;
  paint();
}

async function upgrade(list) {
  for (const u of list) {
    data.busy = u.id;
    paint();
    const ok = await attempt(call("run_winget_upgrade", { pkgId: u.id }));
    if (ok !== undefined) {
      data.list = data.list.filter((x) => x.id !== u.id);
      toast(t("up.done", { name: u.name }));
    }
  }
  data.busy = "";
  paint();
}

export function upgrades(page) {
  paint = () => {
    if (!page.alive()) return;
    const { list, running, busy } = data;
    page.head(h("p", { class: "lede" }, t("up.lede"), "  ", !running && !busy && link(t("scan.again"), load)), (running || busy) && progress());
    page.list(list.length ? card(list.map((u) => row({
      name: u.name, sub: u.id, note: `${u.current_version} → ${u.available_version}`, tail: button(t(busy === u.id ? "up.busy" : "up.one"), () => upgrade([u]), "small", { disabled: !!busy }),
    }))) : !running && empty(t("up.none")));
    if (list.length > 1) page.bar(h("span", {}, t("up.count", { n: list.length })), h("div", { class: "push" }, button(t("up.all"), () => upgrade([...list]), "main", { disabled: !!busy })));
    else page.bar();
  };
  paint();
  if (!data.loaded) load();
}
