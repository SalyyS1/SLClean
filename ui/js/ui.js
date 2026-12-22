// Các mảnh giao diện dùng lại ở nhiều màn hình.
import { h, icon } from "./dom.js";
import { t } from "./i18n.js";

export const button = (label, onclick, kind = "", props = {}) => h("button", { type: "button", class: `btn ${kind}`, onclick, ...props }, label);
export const link = (label, onclick, props = {}) => h("button", { type: "button", class: "link", onclick, ...props }, label);

export function segmented(options, value, onpick, label) {
  return h("div", { class: "seg", role: "group", "aria-label": label },
    options.map(([id, text]) => h("button", { type: "button", "data-key": `seg-${id}`, "aria-pressed": String(id === value), onclick: () => id !== value && onpick(id) }, text)));
}

/** state: true | false | "some" */
export function check(key, state, label, onchange, disabled = false) {
  return h("input", {
    type: "checkbox", "data-key": key, "aria-label": label, checked: state === true, indeterminate: state === "some", disabled,
    onclick: (e) => e.stopPropagation(), onchange: (e) => onchange(e.target.checked),
  });
}

export const toggle = (key, state, label, onchange, disabled = false) =>
  h("input", { type: "checkbox", class: "switch", role: "switch", "data-key": key, "aria-label": label, checked: state, disabled, onchange: (e) => onchange(e.target.checked, e.target) });

export const chevron = (open) => {
  const svg = icon("chevron", 16);
  svg.setAttribute("class", open ? "chev open" : "chev");
  return svg;
};

export const tag = (text, kind = "") => h("span", { class: `tag ${kind}` }, text);

/** Dòng danh sách. `lead` đứng trước (ô tick), `tail` đứng sau (nút, mũi tên). */
export function row({ lead, name, tags = [], sub, note, size, tail, kind = "", onclick, title }) {
  return h("div", { class: `row ${onclick ? "tap" : ""} ${kind}`, onclick, title },
    lead,
    h("div", { class: "body" }, h("div", { class: "name" }, h("span", {}, name), tags), sub && h("div", { class: "sub" }, sub)),
    note && h("div", { class: "side-note" }, note),
    size !== undefined && h("div", { class: "size" }, size),
    tail);
}

export const card = (...rows) => h("div", { class: "card" }, rows);

export function section(title, about, sum, ...body) {
  return h("section", { class: "section" }, h("header", {}, h("h2", {}, title), about && h("p", {}, about), sum && h("span", { class: "sum" }, sum)), body);
}

export function empty(title, text, action, aside) {
  return h("div", { class: "empty" }, h("h2", {}, title), text && h("p", {}, text), action, aside && h("p", { class: "aside" }, aside));
}

/** Vạch tiến trình; không biết phần trăm thì chạy qua lại. */
export function progress(fraction) {
  const known = typeof fraction === "number";
  return h("div", { class: `progress ${known ? "" : "busy"}`, role: "progressbar", "aria-label": t("scan.running"), "aria-valuenow": known ? String(Math.round(fraction * 100)) : undefined },
    h("i", { vars: known ? { "--v": `${(fraction * 100).toFixed(1)}%` } : {} }));
}

export const meter = (fraction, low = false, big = false) =>
  h("div", { class: `meter ${big ? "big" : ""}` }, h("i", { class: low ? "low" : "", vars: { "--v": `${Math.min(100, Math.max(0, fraction * 100)).toFixed(1)}%` } }));

export function toast(text) {
  const el = h("div", { class: "toast" }, text);
  document.getElementById("toasts").append(el);
  setTimeout(() => el.remove(), 3500 + text.length * 45);
}

/** Mã lỗi ngắn từ backend → câu cho người dùng; lỗi lạ hiện nguyên văn. */
export function errorText(e) {
  const code = String(e?.message ?? e);
  const known = t(`err.${code}`);
  return known === `err.${code}` ? t("err.other", { e: code }) : known;
}

/** Chạy một việc, báo lỗi bằng toast. Trả undefined khi hỏng. */
export async function attempt(promise) {
  try {
    return await promise;
  } catch (e) {
    toast(errorText(e));
    return undefined;
  }
}
