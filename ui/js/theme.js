// Sáng/tối: theo Windows, trừ khi người dùng chọn cố định.
const media = window.matchMedia("(prefers-color-scheme: dark)");
const KEY = "slclean.theme";

export const themeChoice = () => localStorage.getItem(KEY) ?? "system";

export function applyTheme(choice) {
  if (choice === "system") localStorage.removeItem(KEY);
  else if (choice) localStorage.setItem(KEY, choice);
  const now = themeChoice();
  document.documentElement.dataset.theme = now === "system" ? (media.matches ? "dark" : "light") : now;
}

media.addEventListener("change", () => applyTheme());
