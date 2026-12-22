// Dữ liệu mẫu và cầu nối window.__TAURI__ giả để mở giao diện trong trình duyệt thường. Chạy bên
// trong trang (qua addInitScript) nên không được tham chiếu gì bên ngoài hàm.
export function installFakeBackend(options) {
  const GB = 1024 ** 3, MB = 1024 ** 2, DAY = 86400, NOW = Math.floor(Date.now() / 1000);
  const H = "C:\\Users\\an", L = `${H}\\AppData\\Local`, R = `${H}\\AppData\\Roaming`;
  const T = (vi, en) => ({ vi, en: en ?? vi });
  const cat = (id, group, label, path, safety, bytes, x = {}) => ({
    id, group, label, note: x.note ?? T("Cache tải về, công cụ tự tải lại.", "Downloaded cache, fetched again when needed."), path, paths: [path], safety, keep_root: true, needs_admin: false,
    excludes: [], min_age_hours: 0, shares_links: false, in_use_by: null, bytes, files: 100, denied: 0, shared: 0, recent: 0, ...x,
  });
  const all = [
    cat("wu-download", "system", T("Windows Update — gói đã tải", "Windows Update — downloads"), "C:\\Windows\\SoftwareDistribution\\Download", "safe", 7.25 * GB, { needs_admin: true }),
    cat("user-temp", "system", T("Temp người dùng", "User temp"), `${L}\\Temp`, "safe", 0.42 * GB, { min_age_hours: 24, recent: 180 * MB, denied: 2, excludes: [`${L}\\Temp\\claude`] }),
    cat("uv-cache", "package", T("uv — cache"), `${L}\\uv\\cache`, "safe", 0.76 * GB, { shared: 3.3 * GB }),
    cat("npm-cache", "package", T("npm — cache"), `${L}\\npm-cache`, "safe", 0.38 * GB),
    cat("edge-default", "browser", T("Edge — Default — cache"), `${L}\\Microsoft\\Edge\\User Data\\Default`, "safe", 0.54 * GB, { in_use_by: "Edge" }),
    cat("zen-default", "browser", T("Zen Browser — Default (release) — cache"), `${L}\\zen\\Profiles\\x`, "safe", 0.45 * GB),
    cat("claude-old-versions", "ai", T("Claude Code — phiên bản cũ", "Claude Code — old versions"), `${H}\\.local\\share\\claude\\versions`, "safe", 0.68 * GB, { keep_root: false }),
    cat("updater-notes", "app", T("Notes — bộ cài cập nhật đã tải", "Notes — downloaded updates"), `${L}\\notes-updater`, "safe", 0.12 * GB),
    cat("tiny", "app", T("Zoom — logs"), `${R}\\Zoom\\logs`, "safe", 40000),
    cat("modrinth-meta", "game", T("Modrinth — meta"), `${R}\\ModrinthApp\\meta`, "rebuild", 2.82 * GB),
    cat("gradle-caches", "package", T("Gradle — caches"), `${H}\\.gradle\\caches`, "rebuild", 0.9 * GB),
    cat("claude-projects", "ai", T("Claude Code — bản ghi phiên", "Claude Code — session transcripts"), `${H}\\.claude\\projects`, "review", 6.42 * GB),
    cat("root-d-tmp", "temp", T("D:\\tmp"), "D:\\tmp", "review", 1.4 * GB, { min_age_hours: 24 }),
  ];
  const art = (path, kind, tool, gb, days) => ({ path: `${path}\\${kind}`, project: path, kind, tool, bytes: gb * GB, files: 10, modified: NOW - days * DAY });
  const artifacts = [
    art(`${H}\\.gemini\\antigravity\\scratch\\demo\\src-tauri`, "target", "Cargo", 9.09, 1), art("D:\\Code\\game", "target", "Cargo", 5.65, 0),
    art("D:\\Project\\shop", "node_modules", "npm / pnpm / yarn", 0.61, 74), art("D:\\tmp\\old\\web", "node_modules", "npm / pnpm / yarn", 0.5, 90),
  ];
  const app = (id, name, publisher, gb, x = {}) => ({
    id, kind: "desktop", name, publisher, version: "1.0", install_dir: `C:\\Program Files\\${name}`, installed: NOW - 400 * DAY, last_used: 0, usage_known: true, run_count: 0, running: false, bytes: gb * GB,
    files: 1, denied: 0, measured: true, dead: false, system_component: false, folder_exists: true, needs_admin: false, msi: false, has_quiet: true, ...x,
  });
  const boot = (id, name, command, x = {}) => ({ id, name, command, target: command, source: "run", enabled: true, last_used: NOW - 3 * DAY, usage_known: true, running: false, system: false, broken: false, needs_admin: false, ...x });
  const node = (path, gb, children = []) => ({ path, bytes: gb * GB, files: Math.round(gb * 900), children });
  const drives = [{ mount: "C:", name: "Windows", total: 119.8 * GB, free: 2.9 * GB }, { mount: "D:", name: "Data", total: 117.2 * GB, free: 7.2 * GB }];
  const session = (id, title, x = {}) => ({
    id, session_key: id, agent: "claude", agent_label: "Claude Code", title, summary: "Sửa luồng đăng nhập và thêm kiểm thử.", first_prompt: null, last_prompt: "chạy lại test giúp mình", workspace: "D:\\Project\\shop", workspace_exists: true,
    artifacts: [], primary_path: `${H}\\.claude\\projects\\p\\${id}.jsonl`, paths: [`${H}\\.claude\\projects\\p\\${id}.jsonl`], bytes: 220 * MB, turn_count: 40, started_at: NOW - 9 * DAY, last_active_at: NOW - 5 * DAY, idle_hours: 120, idle_days: 5, status: "idle", verdict: "review", user_note: "", user_tags: [], pinned_keep: false, note_updated_at: null, ...x,
  });
  const settings = { language: options.lang, extra_roots: ["E:\\Work"], excluded_roots: [], to_trash: false, simple_mode: true, free_space_budget_gb: 5, skip_update_check_on_launch: false };
  const listeners = {}, calls = [];
  const emit = (event, payload) => (listeners[event] ?? []).forEach((fn) => fn({ payload }));
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const commands = {
    ui_language: () => settings.language, get_settings: () => ({ ...settings }), save_settings: (a) => void Object.assign(settings, a.settings), is_elevated: () => options.elevated ?? false, list_drives: () => structuredClone(drives),
    check_for_updates: () => ({ current_version: "1.0.0", latest_version: "1.0.1", update_available: true, release_url: "https://github.com/SalyyS1/SLClean/releases", setup_url: "x", notes_preview: "Sửa lỗi nhỏ." }),
    recycle_bin_info: () => ({ items: 12, bytes: 0.67 * GB }), empty_recycle_bin: () => ({ items: 12, bytes: 0.67 * GB }),
    scan_catalog: async () => { const catalog = all.filter((e) => !settings.excluded_roots.some((x) => e.path.startsWith(`${x}\\`))); emit("catalog-start", catalog.map(({ bytes, files, denied, shared, recent, ...e }) => e)); for (const e of catalog) { await wait(options.slow ?? 5); emit("catalog-item", e); } return catalog; },
    scan_artifacts: async () => { for (const a of artifacts) emit("artifact-found", a); return artifacts; },
    clean: async (a) => { const out = []; for (const i of a.items) { await wait(20); const stuck = i.id === "edge-default"; const r = { id: i.id, freed: stuck ? 0.5 * GB : 0.4 * GB, removed: 3, skipped: stuck ? 4 : 0, kept: 0, error: stuck ? "skipped" : null }; out.push(r); emit("clean-progress", r); } if (!a.toTrash) drives[0].free += 3 * GB; return out; },
    scan_apps: () => [app("a1", "Blockbench", "JannisX11", 0.4, { last_used: NOW - 3 * DAY }), app("a2", "Old Game Launcher", "Some Studio", 12.2), app("a3", "Auto-Tune Central", "Antares", 0, { dead: true, folder_exists: false }), app("a4", "Visual C++ Redistributable", "Microsoft", 0.02, { system_component: true }), app("a5", "Paint", "Microsoft", 0.05, { kind: "store", running: true })],
    uninstall_app: () => ({ gone: true, leftover_dir: "C:\\x", freed: 0 }), batch_uninstall_apps: (a) => a.ids.map((id) => ({ id, ok: true, gone: true })), remove_dead_app: () => ({ gone: true, freed: 0 }),
    scan_leftovers: () => { const l = [{ id: "left:1", path: `${L}\\OldLauncher`, area: "appdata", note: T("x"), modified: NOW - 120 * DAY, has_exe: false, last_used: 0, needs_admin: false, verdict: "safe_delete", reason: T("Không app nào nhận, không có file chạy.", "No app claims it and it holds no programs.") }, { id: "left:2", path: "C:\\ProgramData\\Privax", area: "programdata", note: T("x"), modified: NOW - 20 * DAY, needs_admin: true, verdict: "review", reason: T("Mới được ghi gần đây.", "Written to recently.") }]; emit("leftovers-list", l); emit("leftover-size", { id: "left:1", bytes: 310 * MB, done: true }); return l; },
    scan_ai_junk: () => ({ findings: [{ id: "ai:1", path: "D:\\demo-landing", name: "demo-landing", verdict: "review", confidence: 70, bytes: 90 * MB, modified: NOW - 40 * DAY, git_dirty: true, reason_vi: "Dự án thử nghiệm bỏ lâu.", reason_en: "Abandoned experiment.", impact_vi: "", impact_en: "" }] }),
    scan_hygiene: () => ({ findings: Array.from({ length: 14 }, (_, i) => ({ path: `${H}\\empty-${i}`, kind: "empty_directory", detail: "Empty directory" })) }),
    scan_winget_upgrades: () => [{ name: "Git", id: "Git.Git", current_version: "2.51", available_version: "2.52", source: "winget" }, { name: "Node.js", id: "OpenJS.NodeJS", current_version: "24.1", available_version: "24.3", source: "winget" }], run_winget_upgrade: () => "ok",
    scan_big_files: async () => { emit("big-progress", { files: 210000, bytes: 80 * GB, found: 2 }); await wait(options.slow ?? 5); return { files: [{ path: "D:\\pagefile.sys", bytes: 16 * GB, modified: NOW, ext: "sys", locked: true }, { path: `${H}\\Downloads\\Recording 2026-08.mp4`, bytes: 1.9 * GB, modified: NOW - 130 * DAY, ext: "mp4", locked: false }], map: [node("C:\\", 116, [node("C:\\Users", 71, [node("C:\\Users\\an", 70, [])]), node("C:\\Windows", 31)]), node("D:\\", 110, [node("D:\\Game", 20), node("D:\\Code\\game", 9)])], denied: 1, scanned_files: 1, scanned_bytes: 1 }; },
    scan_duplicates: () => ({ groups: [{ bytes: 512 * MB, wasted: 1024 * MB, files: [{ path: "D:\\Drive\\SkyPvP.zip", modified: NOW - 300 * DAY }, { path: "D:\\Maps\\SkyPvP.zip", modified: NOW - 120 * DAY }, { path: "D:\\Maps\\SkyPvP copy.zip", modified: NOW - 20 * DAY }] }], wasted: 1024 * MB, scanned_files: 1, hashed_files: 1 }),
    scan_startup: () => [boot("s1", "Steam", "D:\\Game\\Steam\\steam.exe -silent"), boot("s2", "Spotify", `${R}\\Spotify\\Spotify.exe`, { broken: true, target: null }), boot("s3", "Radmin VPN", "C:\\Program Files (x86)\\Radmin VPN\\RvRvpnGui.exe", { needs_admin: true, enabled: false }), boot("s4", "SecurityHealth", "C:\\Windows\\system32\\SecurityHealthSystray.exe", { system: true })],
    set_startup_enabled: () => null, remove_startup_entry: () => null, render_startup_audit_html_text: () => "<html>", memory_stats: () => ({ total_phys_bytes: 31.7 * GB, avail_phys_bytes: 9.5 * GB, used_phys_bytes: 22.2 * GB, used_pct: 70 }),
    list_top_processes: () => [{ pid: 10, name: "zen.exe", exe_path: "C:\\Program Files\\Zen Browser\\zen.exe", memory_bytes: 3.1 * GB, cpu_pct: 4, protected_system: false }, { pid: 4, name: "Memory Compression", exe_path: "", memory_bytes: 1.4 * GB, cpu_pct: 0, protected_system: true }], reduce_memory: () => ({ freed_bytes: 2 * GB }), terminate_process: () => null,
    list_system_tweaks: () => [{ id: "t1", category: "shell", title: T("Hiện đuôi file", "Show file extensions"), note: T("Thấy rõ .exe giả dạng tài liệu.", "Spot programs posing as documents."), needs_admin: false, recommended: true, enabled: false }, { id: "t2", category: "privacy", title: T("Tắt ID quảng cáo", "Turn off advertising ID"), note: T("App không theo dõi chéo được.", "Apps can't track you across each other."), needs_admin: true, recommended: false, enabled: true }], set_system_tweak: (a) => ({ enabled: a.enabled }), run_maintenance_action: () => "ok",
    find_locking_processes: () => [{ pid: 77, name: "Cursor", app_type: "MainWindow", restartable: true }], pick_file_path: () => "D:\\a.txt", pick_folder: () => options.folder ?? "D:\\Reports",
    scan_ai_sessions: () => ({ sessions: [session("c1", "Sửa đăng nhập cho shop"), session("c2", "Thử nghiệm landing page", { status: "abandoned", idle_days: 60, last_active_at: NOW - 60 * DAY }), session("c3", "Thiết kế hệ thống chiến đấu", { pinned_keep: true, user_note: "giữ lại để tham khảo" })] }), save_ai_session_note: () => ({}), delete_ai_session_note: () => null, export_ai_sessions_html: () => "<html>",
    clean_ledger_summary: () => ({ total_runs: 7, lifetime_freed_bytes: 41.3 * GB }), list_clean_ledger: () => ({ runs: [{ run_id: "r1", timestamp: NOW - 2 * DAY, to_trash: false, total_freed: 6.1 * GB, total_removed: 9000, total_skipped: 12, items: [{ id: "npm-cache", freed: 0.4 * GB }, { id: "uv-cache", freed: 0.7 * GB }] }] }),
    history_list: () => [{ at: NOW - 9 * DAY, items: 40, bytes: 1 }, { at: NOW - 4 * DAY, items: 40, bytes: 1 }, { at: NOW, items: 41, bytes: 1 }], history_diff: (a) => ({ from: a.from, to: a.to, total_delta: 3.2 * GB, drives: [], changes: [{ id: "x", vi: "game · target", en: "game · target", group: "build", before: 1 * GB, after: 5 * GB, delta: 4 * GB }, { id: "y", vi: "npm — cache", en: "npm — cache", group: "package", before: 0.8 * GB, after: null, delta: -0.8 * GB }] }),
    export_audit_report: (a) => a.path, render_digest_html_text: () => "<html>", audit_current_settings: () => ({ missing_extra_roots: ["E:\\Work"], missing_excluded_roots: [] }),
  };
  const silent = ["record_snapshot", "cancel_scan", "relaunch_as_admin", "open_update_url", "install_update"];
  window.__calls = calls;
  window.__TAURI__ = {
    core: { invoke: async (name, args) => { calls.push([name, structuredClone(args ?? {})]); if (commands[name]) return structuredClone(await commands[name](args)); if (silent.includes(name)) return null; throw new Error(`unknown command ${name}`); } },
    event: { listen: async (name, fn) => { (listeners[name] ??= []).push(fn); return () => (listeners[name] = listeners[name].filter((f) => f !== fn)); } },
    opener: { revealItemInDir: async (p) => void calls.push(["reveal", p]) },
  };
}
