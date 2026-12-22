import { call } from "../backend.js";
import { confirmBox } from "../dialog.js";
import { h } from "../dom.js";
import { baseName } from "../format.js";
import { t } from "../i18n.js";
import { attempt, button, card, empty, row, section } from "../ui.js";

let path = "";
let found = null;
let paint = () => {};

async function look() {
  if (!path.trim()) return;
  found = (await attempt(call("find_locking_processes", { path: path.trim() }))) ?? null;
  paint();
}

async function choose(command) {
  const p = await attempt(call(command, { title: t("lock.pick") }));
  if (!p) return;
  path = p;
  look();
}

async function end(p) {
  if (!(await confirmBox({ title: t("mem.askEnd", { name: p.name }), lines: [t("mem.endNote")], action: t("mem.end"), danger: true }))) return;
  await attempt(call("terminate_process", { pid: p.pid }));
  look();
}

export function locks(page) {
  paint = () => {
    if (!page.alive()) return;
    page.head(h("p", { class: "lede" }, t("lock.lede")));
    const input = h("input", { class: "field", "data-key": "lock-path", value: path, placeholder: "D:\\…", "aria-label": t("lock.path"), vars: { flex: "1" }, oninput: (e) => (path = e.target.value), onkeydown: (e) => e.key === "Enter" && look() });
    page.list(
      h("div", { class: "notice" }, input, button(t("lock.file"), () => choose("pick_file_path")), button(t("lock.folder"), () => choose("pick_folder")), button(t("lock.check"), look, "", { "data-key": "lock-go" })),
      found && (found.length
        ? section(t("lock.by", { name: baseName(path) }), "", null, card(found.map((p) => row({ name: p.name || `PID ${p.pid}`, sub: `PID ${p.pid} · ${p.app_type}`, tail: button(t("mem.end"), () => end(p), "small") }))))
        : empty(t("lock.none"), t("lock.noneNote"))));
  };
  paint();
}
