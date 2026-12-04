// Luồng: quét (ổ đĩa + danh mục + artifact, chạy song song) → người dùng tick → xác nhận → dọn
// → cập nhật lại ổ đĩa. Vẽ hàng/lọc/sắp xếp ở ledger-view-and-rows.js, cài đặt ở
// settings-dialog.js, chuỗi ở i18n-strings.js (đều nạp trước, dùng chung biến toàn cục).
"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { revealItemInDir } = window.__TAURI__.opener;

let drives = [];
let freeSpaceBudgetGb = null;

function updateBudgetAlert(budgetGb) {
  if (budgetGb !== undefined) freeSpaceBudgetGb = budgetGb;
  const el = $("#budget-alert");
  if (!el) return;
  if (!freeSpaceBudgetGb || freeSpaceBudgetGb <= 0) {
    el.hidden = true;
    return;
  }
  const thresholdBytes = freeSpaceBudgetGb * 1024 * 1024 * 1024;
  const low = drives.filter((d) => d.free < thresholdBytes).map((d) => d.mount);
  el.hidden = low.length === 0;
  if (low.length) {
    el.textContent = t("rail.budgetWarn", { drives: low.join(", "), gb: freeSpaceBudgetGb });
  }
}

// ---------- Ngôn ngữ ----------
function setLanguage(next) {
  lang = next;
  applyI18n();
  $("#btn-lang").textContent = lang === "vi" ? "EN" : "VI";
  renderAll();
  renderApps();
  renderHistory();
  if (typeof renderTweaks === "function") renderTweaks();
  if (typeof renderProcesses === "function") renderProcesses();
  if (typeof refreshMemoryStats === "function") refreshMemoryStats();
  if (typeof renderSessions === "function") renderSessions();
  loadDrives();
  loadRecycle();
}

async function loadLanguage() {
  try {
    lang = await invoke("ui_language");
  } catch {
    lang = "vi";
  }
  applyI18n();
  $("#btn-lang").textContent = lang === "vi" ? "EN" : "VI";
}

// ---------- Ổ đĩa ----------
async function loadDrives() {
  drives = await invoke("list_drives");
  const ul = $("#drives");
  ul.innerHTML = "";
  for (const d of drives) {
    const used = d.total - d.free;
    const pct = (used / d.total) * 100;
    const li = document.createElement("li");
    li.className = "drive";
    li.dataset.mount = d.mount.toUpperCase();
    li.innerHTML = `
      <div class="drive__head">
        <span><span class="drive__mount">${esc(d.mount)}</span><span class="drive__name">${esc(d.name || "")}</span></span>
        <span class="drive__free"><b>${fmtBytes(d.free)}</b> ${t("rail.free")} / ${fmtBytes(d.total)}</span>
      </div>
      <div class="drive__bar" style="--pct:${pct.toFixed(1)}%">
        <span class="drive__used ${pct > 95 ? "drive__used--tight" : pct > 85 ? "drive__used--warm" : ""}"></span>
        <span class="drive__gain"></span>
      </div>`;
    ul.appendChild(li);
  }
  paintGains();
  updateBudgetAlert();
  updateRailHealthPill();
}

function updateRailHealthPill() {
  const pill = $("#rail-health-pill");
  if (!pill || !drives.length) return;
  let minFreePct = 100;
  for (const d of drives) {
    if (d.total > 0) {
      const freePct = (d.free / d.total) * 100;
      if (freePct < minFreePct) minFreePct = freePct;
    }
  }
  const grade = minFreePct >= 20 ? "A" : minFreePct >= 15 ? "B" : minFreePct >= 10 ? "C" : minFreePct >= 5 ? "D" : "F";
  const color = grade === "A" || grade === "B" ? "#4ade80" : grade === "C" ? "#fbbf24" : "#f87171";
  pill.hidden = false;
  pill.style.color = color;
  pill.style.borderColor = color;
  pill.title = lang === "vi"
    ? "Bấm để xuất Báo cáo Sức khỏe Ổ đĩa (HTML)"
    : "Click to export Workstation Drive Health Digest (HTML)";
  pill.textContent = (lang === "vi" ? "Sức khỏe ổ đĩa: Hạng " : "Disk Health: Grade ") + grade + " (" + minFreePct.toFixed(1) + "% free) ↗";
}

function exportDriveHealthDigest() {
  if (!drives.length) return;
  let minFreePct = 100;
  let totalBytes = 0, freeBytes = 0;
  for (const d of drives) {
    totalBytes += d.total || 0;
    freeBytes += d.free || 0;
    if (d.total > 0) {
      const pct = (d.free / d.total) * 100;
      if (pct < minFreePct) minFreePct = pct;
    }
  }
  const grade = minFreePct >= 20 ? "A" : minFreePct >= 15 ? "B" : minFreePct >= 10 ? "C" : minFreePct >= 5 ? "D" : "F";
  const reclaimable = [...items.values()].filter((i) => !i.gone && i.bytes > 0).reduce((s, i) => s + i.bytes, 0);
  const rows = drives.map((d) => {
    const used = Math.max(0, (d.total || 0) - (d.free || 0));
    const usedPct = d.total > 0 ? (used / d.total) * 100 : 0;
    const freePct = 100 - usedPct;
    const status = freePct < 5 ? "CRITICAL" : freePct < 15 ? "WARNING" : "HEALTHY";
    return `<tr><td><b>${esc(d.mount)}</b> ${esc(d.name || "")}</td><td style="text-align:right;font-family:monospace">${fmtBytes(d.free)}</td><td style="text-align:right;font-family:monospace">${fmtBytes(d.total)}</td><td style="text-align:right;font-family:monospace">${freePct.toFixed(1)}%</td><td>${status}</td></tr>`;
  }).join("");
  const html = `<!doctype html><html><head><meta charset="utf-8"><title>SLClean Rem Aqua — Drive Health Digest</title><style>body{font-family:system-ui,sans-serif;background:#09131e;color:#ebf7fc;padding:24px;max-width:920px;margin:0 auto}h1{color:#5fd4f4}table{width:100%;border-collapse:collapse;margin-top:16px}th,td{border-bottom:1px solid rgba(114,211,244,0.16);padding:8px 10px;text-align:left;font-size:13px}th{color:#84a8be;text-transform:uppercase;font-size:11px}.cards{display:grid;grid-template-columns:repeat(3,1fr);gap:12px;margin:16px 0}.card{background:#0f1e2e;border:1px solid rgba(114,211,244,0.22);border-radius:10px;padding:12px}</style></head><body><h1>SLClean Rem Aqua — Workstation Drive Health Digest</h1><div class="cards"><div class="card"><div>Overall Grade</div><strong style="font-size:24px;color:#5fd4f4">Grade ${grade}</strong></div><div class="card"><div>Total Free Space</div><strong style="font-size:20px">${fmtBytes(freeBytes)} / ${fmtBytes(totalBytes)}</strong></div><div class="card"><div>Detected Reclaimable</div><strong style="font-size:20px;color:#f48fb1">${fmtBytes(reclaimable)}</strong></div></div><table><thead><tr><th>Drive</th><th style="text-align:right">Free</th><th style="text-align:right">Total</th><th style="text-align:right">Free %</th><th>Status</th></tr></thead><tbody>${rows}</tbody></table></body></html>`;
  downloadBlob("slclean-drive-health-digest.html", "text/html;charset=utf-8", html);
  toast(lang === "vi" ? "Đã xuất báo cáo sức khỏe ổ đĩa (HTML)" : "Exported Drive Health Digest (HTML)");
}

/** Vạch hổ phách trên thanh ổ đĩa = tổng các mục đã tick nằm trên ổ đó. */
function paintGains() {
  const perDrive = new Map();
  for (const it of items.values()) {
    if (!it.checked || it.gone) continue;
    const m = String(it.path).slice(0, 2).toUpperCase();
    perDrive.set(m, (perDrive.get(m) || 0) + it.bytes);
  }
  for (const li of document.querySelectorAll(".drive")) {
    const d = drives.find((x) => x.mount.toUpperCase() === li.dataset.mount);
    if (!d) continue;
    const gain = ((perDrive.get(li.dataset.mount) || 0) / d.total) * 100;
    li.querySelector(".drive__bar").style.setProperty("--gain", `${Math.min(gain, 100).toFixed(2)}%`);
  }
}

// ---------- Quyền admin ----------
async function loadElevation() {
  try {
    elevated = await invoke("is_elevated");
  } catch {
    elevated = false;
  }
  $("#btn-admin").hidden = elevated;
  $("#admin-note").hidden = !elevated;
}

// ---------- Quét ----------
const scanStats = { total: 0, done: 0, artifacts: 0 };

function paintScanProgress() {
  const bar = $("#scanbar");
  bar.hidden = !scanning;
  if (!scanning) return;
  const pct = scanStats.total ? (scanStats.done / scanStats.total) * 100 : 0;
  $("#scanbar-fill").style.setProperty("--pct", `${pct.toFixed(1)}%`);
  $("#hero-sub").textContent = t("hero.measuring", { done: scanStats.done, total: scanStats.total, art: scanStats.artifacts });
}

function catalogItem(c, measuring) {
  return {
    id: c.id, group: c.group, label: c.label, note: c.note, path: c.path, paths: c.paths,
    bytes: c.bytes || 0, files: c.files || 0, safety: c.safety, keepRoot: c.keep_root, needsAdmin: c.needs_admin,
    checked: !measuring && c.safety === "safe" && c.bytes > 0 && !(c.needs_admin && !elevated),
    gone: false, partial: (c.denied || 0) > 0, age: null, measuring,
  };
}

async function scan() {
  if (scanning) return;
  scanning = true;
  scanCancelled = false;
  for (const [k, it] of items) if (it.group !== "leftover" && it.group !== "aisession") items.delete(k);
  Object.assign(scanStats, { total: 0, done: 0, artifacts: 0 });
  renderAll();
  $("#empty-artifacts").hidden = false;
  $("#empty-artifacts").textContent = t("artifacts.searching");
  $("#empty-flat").hidden = true;
  $("#btn-scan").disabled = true;
  $("#btn-quick").disabled = true;
  $("#btn-cancel").hidden = false;
  $("#scan-status").textContent = t("rail.scanning");
  paintScanProgress();
  refreshTotals();

  const unStart = await listen("catalog-start", (e) => {
    scanStats.total = e.payload.length;
    for (const c of e.payload) upsert(catalogItem(c, true));
    paintScanProgress();
  });
  const unProg = await listen("catalog-progress", (e) => updateMeasuring(e.payload.id, e.payload.bytes, e.payload.files));
  const unCat = await listen("catalog-item", (e) => {
    scanStats.done++;
    upsert(catalogItem(e.payload, false));
    paintScanProgress();
  });
  const unArt = await listen("artifact-found", (e) => {
    const a = e.payload;
    scanStats.artifacts++;
    $("#empty-artifacts").hidden = true;
    const projName = a.project.split("\\").filter(Boolean).slice(-1)[0];
    upsert({
      id: `art:${a.path}`, group: "artifacts", project: a.project, label: `${projName} \\ ${a.kind}`, note: a.tool, path: a.path, paths: [a.path],
      bytes: a.bytes, files: a.files, safety: "rebuild", keepRoot: false, needsAdmin: false,
      checked: false, gone: false, partial: false, age: a.modified, measuring: false,
    });
    paintScanProgress();
  });

  const t0 = performance.now();
  try {
    await Promise.all([loadDrives(), invoke("scan_catalog"), invoke("scan_artifacts")]);
    const secs = ((performance.now() - t0) / 1000).toFixed(1);
    $("#scan-status").textContent = t("rail.scanDone", { s: secs, n: [...items.values()].filter((i) => i.group !== "leftover").length });
    if (scanStats.artifacts === 0) $("#empty-artifacts").textContent = t("artifacts.none");
    // Chỉ lần quét trọn vẹn mới được ghi mốc: quét dở dang cho số nhỏ giả, lần sau sẽ trông
    // như dung lượng vừa phình lên.
    if (!scanCancelled) await recordSnapshot();
  } catch (err) {
    $("#scan-status").textContent = t("rail.scanError", { e: err });
  } finally {
    unStart(); unProg(); unCat(); unArt();
    scanning = false;
    // Mục chưa kịp đo xong (huỷ giữa chừng) không được để ở trạng thái "đang đo".
    for (const it of items.values()) if (it.measuring) it.measuring = false;
    $("#btn-scan").disabled = false;
    $("#btn-quick").disabled = false;
    $("#btn-cancel").hidden = true;
    $("#hero-sub").textContent = t("hero.subIdle");
    paintScanProgress();
    renderAll();
    loadRecycle();
  }
}

// ---------- Thùng rác ----------
async function loadRecycle() {
  try {
    const r = await invoke("recycle_bin_info");
    $("#recycle-info").textContent = r.items ? t("rail.recycleInfo", { n: r.items, b: fmtBytes(r.bytes) }) : t("rail.recycleEmpty");
    $("#btn-recycle").disabled = r.items === 0;
  } catch {
    $("#recycle-info").textContent = t("rail.recycleUnreadable");
  }
}

// ---------- Dọn ----------
function selected() {
  // Thư mục thừa rỗng vẫn đáng xoá (tự thân thư mục là rác); mục cache rỗng thì không.
  return [...items.values()].filter((i) => i.checked && !i.gone && (i.bytes > 0 || i.group === "leftover"));
}

function openConfirm() {
  const sel = selected();
  if (!sel.length) return;
  const toTrash = $("#to-trash").checked;
  $("#confirm-title").innerHTML = t(sel.length === 1 ? "confirm.titleOne" : "confirm.title", { n: sel.length, b: `<span class="mono">${fmtBytes(sel.reduce((s, i) => s + i.bytes, 0))}</span>` });
  $("#confirm-mode").textContent = toTrash ? t("confirm.trash") : t("confirm.delete");
  $("#confirm-ok").textContent = toTrash ? t("confirm.okTrash") : t("confirm.okDelete");
  const ul = $("#confirm-list");
  ul.innerHTML = "";
  for (const it of sel.sort((a, b) => b.bytes - a.bytes)) {
    const li = document.createElement("li");
    li.innerHTML = `<span class="path" title="${esc(it.paths.join("\n"))}">${esc(L(it.label))}</span><span class="mono">${fmtBytes(it.bytes)}</span>`;
    ul.appendChild(li);
  }
  const reviews = sel.filter((i) => i.safety === "review");
  const warn = $("#confirm-warn");
  warn.hidden = reviews.length === 0;
  if (reviews.length) warn.textContent = t("confirm.warn", { n: reviews.length });
  $("#confirm").showModal();
}

/** Mã lỗi từ backend → câu hiển thị. */
function errorText(code) {
  if (!code) return "";
  if (code.startsWith("trash: ")) return t("err.trash", { e: code.slice(7) });
  return t(`err.${code}`);
}

async function runClean() {
  const sel = selected();
  const toTrash = $("#to-trash").checked;
  const dlg = $("#progress");
  $("#progress-label").textContent = toTrash ? t("progress.trashing") : t("progress.cleaning");
  $("#progress-done").hidden = true;
  $("#progress-close").hidden = true;
  $("#progress-fill").style.setProperty("--pct", "0%");
  $("#progress-now").textContent = "";
  dlg.showModal();

  let done = 0, freed = 0, skipped = 0;
  const un = await listen("clean-progress", (e) => {
    const r = e.payload;
    done++;
    freed += r.freed;
    skipped += r.skipped;
    const it = items.get(r.id);
    $("#progress-fill").style.setProperty("--pct", `${((done / sel.length) * 100).toFixed(1)}%`);
    $("#progress-now").textContent = `${done}/${sel.length} · ${it ? L(it.label) : r.id}${r.error ? " — " + errorText(r.error) : ""}`;
    if (it) {
      it.bytes = Math.max(0, it.bytes - r.freed);
      if (it.bytes === 0 || !r.error) { it.gone = !it.keepRoot || it.bytes === 0; it.checked = false; }
      const li = document.querySelector(`[data-id="${CSS.escape(r.id)}"]`);
      if (li) {
        // Hàng của tab File trùng không có cột cỡ riêng (cỡ nằm ở đầu nhóm).
        const size = li.querySelector(".row__size");
        if (size) size.textContent = fmtBytes(it.bytes);
        li.classList.toggle("row--gone", it.gone);
        li.querySelector("input").checked = false;
        li.classList.remove("row--checked");
        if (it.bytes === 0) li.querySelector("input").disabled = true;
      }
    }
  });
  try {
    await invoke("clean", { items: sel.map((i) => ({ id: i.id, paths: i.paths, keep_root: i.keepRoot })), toTrash });
    $("#progress-label").textContent = t("progress.done");
    const doneEl = $("#progress-done");
    doneEl.hidden = false;
    doneEl.innerHTML = t("progress.freed", { b: fmtBytes(freed) }) + (skipped ? t("progress.skipped", { n: skipped }) : "") + ".";
  } catch (err) {
    $("#progress-label").textContent = t("progress.failed");
    $("#progress-now").textContent = String(err);
  } finally {
    un();
    refreshTotals();
    // Nhóm trùng phải vẽ lại: bản vừa xoá biến mất, nhóm còn một bản thì hết là nhóm trùng.
    refreshDupesAfterClean();
    if (typeof refreshSessionsAfterClean === "function") refreshSessionsAfterClean();
    $("#progress-close").hidden = false;
    loadDrives();
    loadRecycle();
    if (typeof loadCleanLedger === "function") loadCleanLedger();
  }
}

// ---------- Xuất báo cáo kiểm toán (HTML / CSV) & Metadata Dự án ----------
async function loadProjectMeta() {
  try {
    const rep = await invoke("scan_projects", { staleDays: 30 });
    projectMeta.clear();
    for (const p of (rep && rep.projects) || []) {
      projectMeta.set(String(p.project).toLowerCase(), p);
    }
    if (view === "projects") renderProjectsView();
  } catch { /* môi trường giả lập hoặc bản cũ không có scan_projects */ }
}

function downloadBlob(filename, mime, content) {
  const blob = new Blob([content], { type: mime });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

async function exportAuditReport(format) {
  const fmt = format === "csv" ? "csv" : (format === "json" ? "json" : "html");
  const rows = [...items.values()]
    .filter((i) => !i.gone && i.bytes > 0 && i.group !== "bigfile" && i.group !== "dupe")
    .sort((a, b) => b.bytes - a.bytes);
  if (fmt === "csv") {
    const csvEscape = (v) => `"${String(v ?? "").replaceAll('"', '""')}"`;
    const lines = ["id,group,safety,bytes,files,label,path"];
    for (const it of rows) {
      lines.push([it.id, it.group, it.safety, it.bytes, it.files || 0, L(it.label), it.path].map(csvEscape).join(","));
    }
    downloadBlob("slclean-audit-report.csv", "text/csv;charset=utf-8", lines.join("\n"));
  } else if (fmt === "json") {
    const payload = {
      exported_at: new Date().toISOString(),
      total_reclaimable_bytes: rows.reduce((s, i) => s + i.bytes, 0),
      item_count: rows.length,
      items: rows.map((it) => ({
        id: it.id,
        label: L(it.label),
        group: it.group,
        safety: it.safety,
        bytes: it.bytes,
        files: it.files || 0,
        path: it.path,
      })),
    };
    downloadBlob("slclean-audit-report.json", "application/json;charset=utf-8", JSON.stringify(payload, null, 2));
  } else {
    const total = rows.reduce((s, i) => s + i.bytes, 0);
    const trs = rows.map((it) => `<tr><td>${esc(L(it.label))}</td><td>${esc(it.group)}</td><td>${esc(it.safety)}</td><td style="text-align:right;font-family:monospace">${fmtBytes(it.bytes)}</td><td style="font-family:monospace">${esc(it.path)}</td></tr>`).join("");
    const html = `<!doctype html><html><head><meta charset="utf-8"><title>SLClean Audit Report</title><style>body{font-family:system-ui,sans-serif;background:#101512;color:#e6efe9;padding:24px}table{width:100%;border-collapse:collapse;margin-top:16px}th,td{border-bottom:1px solid #2a3730;padding:8px 10px;text-align:left;font-size:13px}th{color:#93a89b;text-transform:uppercase;font-size:11px}</style></head><body><h1>SLClean Audit Report</h1><p>Total reclaimable: <b>${fmtBytes(total)}</b> across ${rows.length} items.</p><table><thead><tr><th>Item</th><th>Group</th><th>Safety</th><th>Size</th><th>Path</th></tr></thead><tbody>${trs}</tbody></table></body></html>`;
    downloadBlob("slclean-audit-report.html", "text/html;charset=utf-8", html);
  }
  toast(t("export.downloaded", { fmt: fmt.toUpperCase() }));
}

// ---------- Toast ----------
let toastTimer;
function toast(msg) {
  const el = $("#toast");
  el.textContent = msg;
  el.classList.add("is-on");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.remove("is-on"), 2600);
}

// ---------- Chọn nhanh ----------
function pick(mode) {
  for (const it of items.values()) {
    if (it.gone || unselectable(it)) continue;
    if (mode === "none") { it.checked = false; continue; }
    if (!passesFilter(it)) continue;
    it.checked = mode === "safe" ? it.safety === "safe" : it.safety === "safe" || it.safety === "rebuild";
  }
  syncVisibleRowChecks();
  refreshTotals();
}

// ---------- Sự kiện ----------
$("#btn-scan").addEventListener("click", scan);
$("#btn-cancel").addEventListener("click", () => { scanCancelled = true; invoke("cancel_scan"); });
$("#btn-clean").addEventListener("click", openConfirm);
$("#btn-quick").addEventListener("click", () => { pick("safe"); openConfirm(); });
$("#confirm").addEventListener("close", () => { if ($("#confirm").returnValue === "ok") runClean(); });
$("#progress-close").addEventListener("click", () => $("#progress").close());
$("#btn-recycle").addEventListener("click", async () => {
  try {
    const before = await invoke("empty_recycle_bin");
    toast(t("toast.recycleDone", { b: fmtBytes(before.bytes) }));
  } catch (err) {
    toast(t("toast.recycleFail", { e: err }));
  }
  loadDrives();
  loadRecycle();
});
$("#btn-admin").addEventListener("click", async () => {
  try {
    await invoke("relaunch_as_admin");
  } catch (err) {
    const code = String(err);
    toast(code === "uac-cancelled" ? t("toast.uacCancel") : code === "already-elevated" ? t("toast.alreadyElevated") : code);
  }
});
$("#btn-lang").addEventListener("click", async () => {
  const next = lang === "vi" ? "en" : "vi";
  setLanguage(next);
  try {
    const s = await invoke("get_settings");
    s.language = next;
    await invoke("save_settings", { settings: s });
  } catch { /* không lưu được thì vẫn đổi cho phiên này */ }
});

// Cách xem + bộ lọc: nhớ lựa chọn qua localStorage, vẽ lại khi đổi.
function syncViewButtons() {
  for (const b of document.querySelectorAll("[data-view]")) b.classList.toggle("is-active", b.dataset.view === view);
  for (const b of document.querySelectorAll("[data-filter]")) b.classList.toggle("is-active", b.dataset.filter === filter);
}
for (const b of document.querySelectorAll("[data-view]")) {
  b.addEventListener("click", () => {
    view = b.dataset.view;
    localStorage.setItem("slclean-view", view);
    syncViewButtons();
    renderAll();
    if (view === "projects" && projectMeta.size === 0) loadProjectMeta();
  });
}
if ($("#btn-export-html")) $("#btn-export-html").addEventListener("click", () => exportAuditReport("html"));
if ($("#btn-export-csv")) $("#btn-export-csv").addEventListener("click", () => exportAuditReport("csv"));
if ($("#btn-export-json")) $("#btn-export-json").addEventListener("click", () => exportAuditReport("json"));
if ($("#rail-health-pill")) {
  $("#rail-health-pill").addEventListener("click", exportDriveHealthDigest);
  $("#rail-health-pill").addEventListener("keydown", (e) => {
    if (e.key === "Enter" || e.key === " ") { e.preventDefault(); exportDriveHealthDigest(); }
  });
}
for (const b of document.querySelectorAll("[data-filter]")) {
  b.addEventListener("click", () => { filter = b.dataset.filter; localStorage.setItem("slclean-filter", filter); syncViewButtons(); renderAll(); });
}
let searchTimer;
$("#search").addEventListener("input", (e) => {
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => { query = e.target.value.trim().toLowerCase(); renderAll(); }, 80);
});
$("#search").addEventListener("keydown", (e) => { if (e.key === "Escape") { e.target.value = ""; query = ""; renderAll(); } });

// Phím tắt cho người dùng chuyên nghiệp: Ctrl+K tìm nhanh, F5 quét lại tab hiện tại, Alt+1..7 chuyển tab, ? xem gợi ý
document.addEventListener("keydown", (e) => {
  const tag = (e.target && e.target.tagName) ? e.target.tagName.toLowerCase() : "";
  const inInput = tag === "input" || tag === "textarea" || tag === "select";
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    const map = { clean: "#search", files: "#big-search", dupes: "#dup-search", apps: "#app-search", sessions: "#sess-search" };
    const input = $(map[activeTab] || "#search");
    if (input) { input.focus(); input.select(); }
  } else if (e.key === "F5" && !e.ctrlKey && !e.metaKey) {
    e.preventDefault();
    if (activeTab === "clean") scan();
    else if (activeTab === "dupes" && typeof scanDuplicates === "function") scanDuplicates();
    else if (activeTab === "files" && typeof scanBig === "function") scanBig();
    else if (activeTab === "sessions" && typeof scanSessions === "function") scanSessions();
  } else if (e.altKey && !e.ctrlKey && !e.metaKey && e.key >= "1" && e.key <= "9") {
    e.preventDefault();
    const order = ["clean", "apps", "leftovers", "files", "dupes", "startup", "history", "optimize", "sessions"];
    const nextTab = order[Number(e.key) - 1];
    if (nextTab && typeof switchTab === "function") switchTab(nextTab);
  } else if (!inInput && e.key === "?" && !e.ctrlKey && !e.metaKey && !e.altKey) {
    e.preventDefault();
    toast(lang === "vi"
      ? "Phím tắt: Ctrl+K tìm · F5 quét lại · Alt+1..7 chuyển tab · Esc xoá lọc"
      : "Shortcuts: Ctrl+K search · F5 rescan · Alt+1..7 switch tabs · Esc clear filter");
  }
});

for (const btn of document.querySelectorAll("[data-pick]")) btn.addEventListener("click", () => pick(btn.dataset.pick));

// Tick cả nhóm (hoặc cả danh sách phẳng): chỉ các hàng đang hiển thị trong nhóm đó.
for (const gc of document.querySelectorAll("[data-group-check]")) {
  gc.addEventListener("change", () => {
    const list = $(`#rows-${gc.dataset.groupCheck}`);
    for (const li of list.children) {
      const it = items.get(li.dataset.id);
      if (!it || it.gone || unselectable(it)) continue;
      it.checked = gc.checked;
    }
    syncVisibleRowChecks();
    refreshTotals();
  });
}

// ---------- Khởi động ----------
(async () => {
  syncViewButtons();
  await loadLanguage();
  await loadElevation();
  try {
    const s = await invoke("get_settings");
    $("#to-trash").checked = !!s.to_trash;
    document.body.classList.toggle("is-simple", !!s.simple_mode);
    freeSpaceBudgetGb = s.free_space_budget_gb ?? null;
  } catch { /* mặc định xoá thẳng */ }
  switchTab(activeTab);
  if (activeTab !== "clean") tabShown.add("clean");
  if (typeof refreshMemoryStats === "function") refreshMemoryStats();
  scan();
})();
