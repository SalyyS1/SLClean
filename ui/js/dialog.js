import { h } from "./dom.js";
import { t } from "./i18n.js";
import { button, segmented } from "./ui.js";

/** Mở hộp thoại; `build(close)` trả nội dung. Trả giá trị truyền cho `close`, Esc là undefined. */
export function openDialog(build) {
  return new Promise((resolve) => {
    let result;
    const dlg = h("dialog", { onclose: () => (dlg.remove(), resolve(result)) });
    const close = (v) => ((result = v), dlg.close());
    dlg.append(...[build(close)].flat(Infinity).filter(Boolean));
    dlg.addEventListener("click", (e) => e.target === dlg && close(undefined));
    document.body.append(dlg);
    dlg.showModal();
  });
}

export function confirmBox({ title, lines = [], action, danger = false }) {
  return openDialog((close) => [
    h("h2", {}, title),
    lines.map((l) => (typeof l === "string" ? h("p", {}, l) : l)),
    h("div", { class: "buttons" }, button(t("cancel"), () => close(false)), button(action, () => close(true), `main ${danger ? "danger" : ""}`, { autofocus: true })),
  ]);
}

/** Hỏi trước khi xoá. Trả {toTrash} hoặc undefined. */
export function confirmDelete({ title, list, lines = [], action, toTrash }) {
  return openDialog((close) => {
    const mode = h("div");
    const paint = () => mode.replaceChildren(
      segmented([["trash", t("del.trash")], ["direct", t("del.direct")]], toTrash ? "trash" : "direct", (v) => ((toTrash = v === "trash"), paint()), t("del.mode")),
      h("p", {}, toTrash ? t("del.trashNote") : t("del.directNote")));
    paint();
    return [
      h("h2", {}, title),
      lines.map((l) => h("p", { class: "strong" }, l)),
      h("ul", {}, list.map(([name, size]) => h("li", {}, h("span", { title: name }, name), h("span", {}, size)))),
      mode,
      h("div", { class: "buttons" }, button(t("cancel"), () => close(undefined)), button(action, () => close({ toTrash }), "main", { autofocus: true })),
    ];
  });
}
