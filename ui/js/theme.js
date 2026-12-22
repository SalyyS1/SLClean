// Sáng/tối: theo Windows, trừ khi người dùng chọn cố định.
const media = window.matchMedia("(prefers-color-scheme: dark)");
const KEY = "slclean.theme";

export const themeChoice = () => localStorage.getItem(KEY) ?? "system";

export const isDark = () => document.documentElement.dataset.theme === "dark";

let changed = () => {};
export const onThemeChange = (fn) => (changed = fn);

export function applyTheme(choice) {
  if (choice === "system") localStorage.removeItem(KEY);
  else if (choice) localStorage.setItem(KEY, choice);
  const now = themeChoice();
  const theme = now === "system" ? (media.matches ? "dark" : "light") : now;
  if (document.documentElement.dataset.theme === theme) return;
  const first = !document.documentElement.dataset.theme;
  document.documentElement.dataset.theme = theme;
  // Thanh tiêu đề của cửa sổ đổi màu cùng phần bên trong; null là để Windows quyết định.
  window.__TAURI__?.window?.getCurrentWindow?.().setTheme(now === "system" ? null : theme).catch(() => {});
  if (!first) changed();
}

media.addEventListener("change", () => applyTheme());
