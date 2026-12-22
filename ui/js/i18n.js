import { STRINGS } from "./strings.js";

let lang = "vi";

export const language = () => lang;

export function setLanguage(l) {
  lang = l === "en" ? "en" : "vi";
  document.documentElement.lang = lang;
}

/** Chuỗi theo khoá, điền các chỗ `{n}`. */
export function t(key, vars = {}) {
  const pair = STRINGS[key];
  if (!pair) return key;
  return pair[lang === "en" ? 1 : 0].replace(/\{(\w+)\}/g, (_, k) => vars[k] ?? "");
}

/** Chuỗi hai ngôn ngữ từ backend, dạng {vi, en}. */
export const pick = (text) => (typeof text === "string" ? text : text?.[lang] ?? text?.vi ?? "");
