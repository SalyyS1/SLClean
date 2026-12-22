// Cầu nối tới các lệnh Rust.
const tauri = window.__TAURI__;

export const call = (command, args) => tauri.core.invoke(command, args);
export const on = (event, fn) => tauri.event.listen(event, (e) => fn(e.payload));
export const reveal = (path) => tauri.opener.revealItemInDir(path).catch(() => {});

/** Những gì mọi màn hình cùng cần; nạp một lần lúc mở app. */
export const env = { elevated: false, settings: {}, version: "", update: null, rootsVersion: 0 };

export async function saveSettings(patch) {
  const next = { ...env.settings, ...patch };
  await call("save_settings", { settings: next });
  env.settings = next;
  // Danh sách thư mục đổi thì mọi kết quả quét cũ không còn đúng.
  if (patch.extra_roots || patch.excluded_roots) env.rootsVersion++;
}
