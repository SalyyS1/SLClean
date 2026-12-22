// Khung chung: phần đầu đứng yên, danh sách cuộn, thanh hành động khi có mục được chọn.
import { fill, h } from "./dom.js";
import { segmented } from "./ui.js";

/** Dựng khung vào `stage`; trả các vùng để màn hình tự vẽ lại từng phần. */
export function frame(stage) {
  const head = h("header", { class: "head" });
  const list = h("div", { class: "scroll" });
  const bar = h("footer", { class: "actionbar", hidden: true });
  stage.replaceChildren(head, list, bar);
  return {
    head: (...kids) => fill(head, ...kids),
    list: (...kids) => fill(list, ...kids),
    top: () => (list.scrollTop = 0),
    bar: (...kids) => {
      bar.hidden = kids.length === 0;
      fill(bar, ...kids);
    },
  };
}

export const titleRow = (title, ...right) => h("div", { class: "title-row" }, h("h1", {}, title), h("div", { class: "push" }, right));

/** Màn hình gồm vài phần nhỏ, chọn bằng thanh chuyển. parts: {id: {label, show(area)}} */
export function tabbed(title, parts) {
  let current = Object.keys(parts)[0];
  return function show(stage) {
    const area = frame(stage);
    const choose = segmented(Object.entries(parts).map(([id, p]) => [id, p.label()]), current, (id) => {
      current = id;
      show(stage);
      stage.querySelector(`[data-key="seg-${id}"]`)?.focus();
    }, title());
    let alive = true;
    const page = {
      ...area,
      // Một phần đang quét dở có thể gọi vẽ lại sau khi người dùng đã chuyển chỗ khác.
      alive: () => alive && stage.contains(choose),
      head: (...kids) => area.head(titleRow(title(), choose), ...kids),
    };
    page.head();
    parts[current].show(page);
    return () => (alive = false);
  };
}
