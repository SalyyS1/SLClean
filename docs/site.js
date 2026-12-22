// Trang có sẵn cả hai ngôn ngữ; CSS chỉ hiện phần khớp với <html lang>.
const root = document.documentElement;
const saved = new URLSearchParams(location.search).get("lang") ?? localStorage.getItem("lang");
root.lang = saved === "vi" || saved === "en" ? saved : navigator.language.startsWith("vi") ? "vi" : "en";
document.getElementById("lang").addEventListener("click", () => {
  root.lang = root.lang === "vi" ? "en" : "vi";
  localStorage.setItem("lang", root.lang);
});
