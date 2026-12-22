import { language, t } from "./i18n.js";

const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** Tách số và đơn vị để con số lớn ở đầu màn hình có thể in hai cỡ chữ. */
export function sizeParts(bytes) {
  let v = Math.max(0, bytes || 0);
  let i = 0;
  while (v >= 1000 && i < UNITS.length - 1) {
    v /= 1024;
    i++;
  }
  const digits = i < 2 ? 0 : v < 10 ? 2 : v < 100 ? 1 : 0;
  return [number(v, digits), UNITS[i]];
}

export const size = (bytes) => sizeParts(bytes).join(" ");

export const number = (n, digits = 0) =>
  new Intl.NumberFormat(language() === "en" ? "en-US" : "vi-VN", { minimumFractionDigits: digits, maximumFractionDigits: digits }).format(n);

/** Giây epoch → "3 ngày trước"; "" khi không biết. */
export function ago(epoch) {
  if (!epoch) return "";
  const days = Math.floor((Date.now() / 1000 - epoch) / 86400);
  if (days < 1) return t("ago.today");
  if (days < 31) return t("ago.days", { n: days });
  if (days < 365) return t("ago.months", { n: Math.floor(days / 30) });
  return t("ago.years", { n: Math.floor(days / 365) });
}

export const when = (epoch) =>
  new Date(epoch * 1000).toLocaleString(language() === "en" ? "en-GB" : "vi-VN", { day: "2-digit", month: "2-digit", year: "numeric", hour: "2-digit", minute: "2-digit" });

export const baseName = (p) => String(p).split(/[\\/]/).filter(Boolean).pop() ?? String(p);
export const parentOf = (p) => String(p).replace(/[\\/][^\\/]+[\\/]?$/, "").replace(/:$/, ":\\");
/** Bỏ tiền tố thư mục người dùng cho gọn: C:\Users\a\x → ~\x */
export const tidyPath = (p) => String(p).replace(/^[A-Z]:\\Users\\[^\\]+(?=\\|$)/i, "~");
