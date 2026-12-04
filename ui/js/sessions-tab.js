// Tab Phien AI (AI Sessions): research full local AI sessions, show what each
// session worked on, when it stopped being used, personal notes, and Keep lock.

let sessReport = null;
let sessScanning = false;
let sessFilter = "all"; // all | abandoned | active | annotated
let sessAgent = "all";
let sessSort = "idle_desc"; // idle_desc | recent_desc | size_desc
let sessStaleDays = 14;
let sessQuery = "";
let sessEditingId = null;

function fmtDateTime(epochSec) {
  if (!epochSec) return "-";
  const d = new Date(epochSec * 1000);
  const pad = (n) => String(n).padStart(2, "0");
  if (lang === "vi") {
    return `${pad(d.getDate())}/${pad(d.getMonth() + 1)}/${d.getFullYear()} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function fmtStoppedSince(s) {
  const dt = fmtDateTime(s.last_active_at);
  if (s.idle_hours < 2) {
    return lang === "vi" ? `Đang dùng lúc này (${dt})` : `Active now (${dt})`;
  }
  if (s.idle_hours < 24) {
    return lang === "vi"
      ? `Dừng ${s.idle_hours} giờ trước (${dt})`
      : `Stopped ${s.idle_hours}h ago (${dt})`;
  }
  return lang === "vi"
    ? `Dừng ${s.idle_days} ngày trước (${dt})`
    : `Stopped ${s.idle_days}d ago (${dt})`;
}

function sessStatusLabel(status) {
  const map = {
    active: t("sess.stActive"),
    recent: t("sess.stRecent"),
    idle: t("sess.stIdle"),
    abandoned: t("sess.stAbandoned"),
    orphaned: t("sess.stOrphaned"),
  };
  return map[status] || status;
}

function syncSessionsIntoItems(report) {
  for (const [k, it] of items) {
    if (it.group === "aisession") items.delete(k);
  }
  if (!report || !Array.isArray(report.sessions)) {
    refreshTotals();
    return;
  }
  for (const s of report.sessions) {
    const locked = Boolean(s.pinned_keep || s.idle_hours < 2);
    items.set(s.id, {
      id: s.id,
      group: "aisession",
      label: { vi: `[${s.agent_label}] ${s.title}`, en: `[${s.agent_label}] ${s.title}` },
      note: { vi: s.summary, en: s.summary },
      paths: s.paths || [s.primary_path],
      bytes: s.bytes || 0,
      files: 1,
      safety: s.verdict === "safe_delete" ? "safe" : "review",
      keepRoot: false,
      needsAdmin: false,
      locked,
      checked: false,
      gone: false,
      partial: false,
      age: s.last_active_at || null,
      measuring: false,
    });
  }
  refreshTotals();
}

async function scanSessions() {
  if (sessScanning) return;
  sessScanning = true;
  const bar = $("#sess-scanbar");
  const btn = $("#btn-sess-scan");
  if (bar) bar.hidden = false;
  if (btn) btn.disabled = true;
  const sub = $("#sess-sub");
  if (sub) sub.textContent = t("sess.scanning");

  try {
    const rep = await invoke("scan_ai_sessions", { roots: [], staleDays: sessStaleDays });
    sessReport = rep;
    syncSessionsIntoItems(rep);
    setTabBadge("sessions", rep.abandoned_count || 0, (rep.abandoned_count || 0) > 0);
    renderSessions();
  } catch (err) {
    toast(t("sess.scanError", { e: String(err) }));
  } finally {
    sessScanning = false;
    if (bar) bar.hidden = true;
    if (btn) btn.disabled = false;
  }
}

function renderSessions() {
  const list = $("#sess-list");
  const empty = $("#empty-sessions");
  if (!list) return;

  if (!sessReport) {
    list.innerHTML = "";
    if (empty) {
      empty.hidden = false;
      empty.textContent = t("sess.emptyIdle");
    }
    return;
  }

  const r = sessReport;
  const hero = $("#sess-hero");
  const sub = $("#sess-sub");
  if (hero) hero.textContent = `${r.total_count} (${fmtBytes(r.total_bytes)})`;
  if (sub) {
    sub.textContent = t("sess.subDone", {
      total: r.total_count,
      abandoned: r.abandoned_count,
      orphaned: r.orphaned_count,
      annotated: r.annotated_count,
    });
  }

  // Update KPI tiles
  const setTxt = (sel, val) => { const el = $(sel); if (el) el.textContent = val; };
  setTxt("#sess-tile-all-val", fmtBytes(r.total_bytes));
  setTxt("#sess-tile-all-meta", t("sess.countItems", { n: r.total_count }));
  setTxt("#sess-tile-abandoned-val", fmtBytes(r.abandoned_bytes));
  setTxt("#sess-tile-abandoned-meta", t("sess.countItems", { n: r.abandoned_count }));
  setTxt("#sess-tile-active-val", String(r.active_count));
  setTxt("#sess-tile-active-meta", t("sess.recentMeta"));
  setTxt("#sess-tile-notes-val", String(r.annotated_count));
  setTxt("#sess-tile-notes-meta", t("sess.pinnedMeta", { n: r.pinned_count }));

  for (const tile of document.querySelectorAll("[data-sess-filter]")) {
    tile.classList.toggle("is-active", tile.dataset.sessFilter === sessFilter);
  }

  // Agent filter chips
  const agentBar = $("#sess-agent-bar");
  if (agentBar) {
    const chips = [
      `<button type="button" class="quick__btn${sessAgent === "all" ? " is-active" : ""}" data-sess-agent="all">${esc(t("sess.allAgents"))} (${r.total_count})</button>`,
    ];
    for (const a of r.agents || []) {
      chips.push(
        `<button type="button" class="quick__btn${sessAgent === a.agent ? " is-active" : ""}" data-sess-agent="${esc(a.agent)}">${esc(a.label)} (${a.count})</button>`,
      );
    }
    agentBar.innerHTML = chips.join("");
    for (const b of agentBar.querySelectorAll("[data-sess-agent]")) {
      b.addEventListener("click", () => {
        sessAgent = b.dataset.sessAgent;
        renderSessions();
      });
    }
  }

  // Filter and sort sessions
  const q = sessQuery.trim().toLowerCase();
  let rows = (r.sessions || []).filter((s) => {
    if (sessAgent !== "all" && s.agent !== sessAgent) return false;
    if (sessFilter === "abandoned" && s.status !== "abandoned" && s.status !== "orphaned") return false;
    if (sessFilter === "active" && s.status !== "active" && s.status !== "recent") return false;
    if (sessFilter === "annotated" && !s.user_note && !(s.user_tags && s.user_tags.length) && !s.pinned_keep) return false;
    if (q) {
      const hay = [
        s.agent_label, s.title, s.summary, s.first_prompt || "", s.last_prompt || "",
        s.workspace || "", s.git_branch || "", s.model || "", s.user_note || "",
        ...(s.user_tags || []),
      ].join(" ").toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  rows = rows.slice().sort((a, b) => {
    if (sessSort === "size_desc") return b.bytes - a.bytes;
    if (sessSort === "recent_desc") return b.last_active_at - a.last_active_at;
    return b.idle_days - a.idle_days || b.bytes - a.bytes;
  });

  list.innerHTML = "";
  if (rows.length === 0) {
    if (empty) {
      empty.hidden = false;
      empty.textContent = r.total_count === 0 ? t("sess.emptyNone") : t("sess.emptyFiltered");
    }
    return;
  }
  if (empty) empty.hidden = true;

  const frag = document.createDocumentFragment();
  for (const s of rows) {
    const mapItem = items.get(s.id);
    const checked = Boolean(mapItem && mapItem.checked);
    const gone = Boolean(mapItem && mapItem.gone);
    const locked = Boolean(s.pinned_keep || s.idle_hours < 2 || gone);

    const card = document.createElement("article");
    card.className = "sess-card"
      + (checked ? " sess-card--checked" : "")
      + (s.pinned_keep ? " sess-card--pinned" : "")
      + (gone ? " sess-card--gone" : "");
    card.dataset.sessId = s.id;

    const tagPills = (s.user_tags || [])
      .map((tg) => `<span class="tag tag--rebuild">${esc(tg)}</span>`)
      .join("");
    const branchPill = s.git_branch ? `<span class="tag tag--area">${esc(s.git_branch)}</span>` : "";
    const modelPill = s.model ? `<span class="tag tag--area">${esc(s.model)}</span>` : "";
    const pinPill = s.pinned_keep ? `<span class="tag tag--safe">${esc(t("sess.keptBadge"))}</span>` : "";
    const wsHtml = s.workspace
      ? `<span class="mono">${esc(shortPath(s.workspace))}</span>${s.workspace_exists ? "" : ` <span class="tag tag--review">${esc(t("sess.wsMissing"))}</span>`}`
      : "";
    const noteHtml = s.user_note
      ? `<div class="sess-card__note"><strong>${esc(t("sess.yourNote"))}:</strong> ${esc(s.user_note)}</div>`
      : "";

    card.innerHTML = `
      <label class="sess-card__check" title="${esc(locked ? t("sess.lockedHint") : t("sess.pickCleanHint"))}">
        <input type="checkbox" data-sess-check="${esc(s.id)}" ${checked ? "checked" : ""} ${locked ? "disabled" : ""}>
      </label>
      <div class="sess-card__body">
        <div class="sess-card__top">
          <span class="tag tag--docs">${esc(s.agent_label)}</span>
          <span class="sess-card__stopped sess-card__stopped--${esc(s.status)}">${esc(sessStatusLabel(s.status))} | ${esc(fmtStoppedSince(s))}</span>
          ${pinPill}${branchPill}${modelPill}${tagPills}
        </div>
        <h3 class="sess-card__title">${esc(s.title)}</h3>
        <p class="sess-card__summary">${esc(s.summary)}</p>
        <div class="sess-card__meta">
          <span>${esc(t("sess.startedAt"))}: ${esc(fmtDateTime(s.started_at))}</span>
          ${s.turn_count ? `<span>${s.turn_count} ${esc(t("sess.turns"))}</span>` : ""}
          ${wsHtml}
        </div>
        ${noteHtml}
      </div>
      <div class="sess-card__side">
        <span class="sess-card__size mono">${fmtBytes(s.bytes)}</span>
        <div class="sess-card__actions">
          <button type="button" class="btn btn--line btn--sm" data-sess-note="${esc(s.id)}">${esc(t("sess.noteBtn"))}</button>
          <button type="button" class="btn btn--ghost btn--sm" data-sess-open="${esc(s.id)}">${esc(t("sess.openBtn"))}</button>
        </div>
      </div>
    `;
    frag.appendChild(card);
  }
  list.appendChild(frag);
}

function openSessionNoteDialog(sessionId) {
  if (!sessReport) return;
  const s = (sessReport.sessions || []).find((x) => x.id === sessionId);
  if (!s) return;
  sessEditingId = s.id;

  const dlg = $("#session-note-dialog");
  if (!dlg) return;
  $("#sess-dlg-title").textContent = `[${s.agent_label}] ${s.title}`;
  $("#sess-dlg-meta").innerHTML = `
    <div><strong>${esc(t("sess.dlgStopped"))}:</strong> ${esc(fmtStoppedSince(s))}</div>
    <div><strong>${esc(t("sess.startedAt"))}:</strong> ${esc(fmtDateTime(s.started_at))} | <strong>${esc(t("sess.dlgSize"))}:</strong> ${fmtBytes(s.bytes)}</div>
    ${s.workspace ? `<div><strong>Workspace:</strong> <span class="mono">${esc(s.workspace)}</span>${s.workspace_exists ? "" : ` (${esc(t("sess.wsMissing"))})`}</div>` : ""}
    <div><strong>Path:</strong> <span class="mono">${esc(s.primary_path)}</span></div>
  `;
  const promptLines = [];
  if (s.first_prompt) promptLines.push(`<div><strong>${esc(t("sess.firstPrompt"))}:</strong> ${esc(s.first_prompt)}</div>`);
  if (s.last_prompt) promptLines.push(`<div><strong>${esc(t("sess.lastPrompt"))}:</strong> ${esc(s.last_prompt)}</div>`);
  if (s.artifacts && s.artifacts.length) promptLines.push(`<div><strong>Artifacts:</strong> ${esc(s.artifacts.join(", "))}</div>`);
  const promptBox = $("#sess-dlg-prompts");
  if (promptLines.length) {
    promptBox.hidden = false;
    promptBox.innerHTML = promptLines.join("");
  } else {
    promptBox.hidden = true;
  }

  $("#sess-dlg-note").value = s.user_note || "";
  $("#sess-dlg-keep").checked = Boolean(s.pinned_keep);

  const selectedTags = new Set(s.user_tags || []);
  for (const chip of dlg.querySelectorAll("[data-sess-tag]")) {
    chip.classList.toggle("is-active", selectedTags.has(chip.dataset.sessTag));
  }
  dlg.showModal();
}

async function saveCurrentSessionNote() {
  if (!sessEditingId || !sessReport) return;
  const dlg = $("#session-note-dialog");
  const note = $("#sess-dlg-note").value.trim();
  const pinnedKeep = $("#sess-dlg-keep").checked;
  const tags = [...dlg.querySelectorAll("[data-sess-tag].is-active")].map((b) => b.dataset.sessTag);

  try {
    const saved = await invoke("save_ai_session_note", {
      sessionId: sessEditingId,
      note,
      tags,
      pinnedKeep,
    });
    const target = (sessReport.sessions || []).find((x) => x.id === sessEditingId);
    if (target) {
      target.user_note = saved.note || "";
      target.user_tags = saved.tags || [];
      target.pinned_keep = Boolean(saved.pinned_keep);
      target.note_updated_at = saved.updated_at;
      if (target.pinned_keep) target.verdict = "keep";
      const mapItem = items.get(target.id);
      if (mapItem) {
        mapItem.locked = Boolean(target.pinned_keep || target.idle_hours < 2);
        if (mapItem.locked) mapItem.checked = false;
      }
    }
    // Recompute summary counters
    sessReport.annotated_count = (sessReport.sessions || []).filter((x) => x.user_note || (x.user_tags && x.user_tags.length)).length;
    sessReport.pinned_count = (sessReport.sessions || []).filter((x) => x.pinned_keep).length;
    refreshTotals();
    renderSessions();
    dlg.close();
    toast(t("sess.noteSaved"));
  } catch (err) {
    toast(String(err));
  }
}

function refreshSessionsAfterClean() {
  if (!sessReport) return;
  renderSessions();
}

onTabFirstShow("sessions", () => scanSessions());

  $("#btn-sess-scan")?.addEventListener("click", () => scanSessions());
  $("#btn-sess-export")?.addEventListener("click", async () => {
    try {
      const html = await invoke("export_ai_sessions_html", { roots: [], staleDays: sessStaleDays });
      downloadBlob("slclean-ai-sessions.html", "text/html", html);
      toast(t("sess.exported"));
    } catch (err) {
      toast(String(err));
    }
  });
  $("#btn-sess-pick-stale")?.addEventListener("click", () => {
    if (!sessReport) return;
    let count = 0;
    for (const s of sessReport.sessions || []) {
      const it = items.get(s.id);
      if (!it || it.gone || it.locked) continue;
      const shouldPick = s.status === "abandoned" || s.status === "orphaned";
      it.checked = shouldPick;
      if (shouldPick) count++;
    }
    refreshTotals();
    renderSessions();
    toast(t("sess.pickedStale", { n: count }));
  });

  $("#sess-search")?.addEventListener("input", (e) => {
    sessQuery = e.target.value || "";
    renderSessions();
  });

  for (const tile of document.querySelectorAll("[data-sess-filter]")) {
    tile.addEventListener("click", () => {
      sessFilter = tile.dataset.sessFilter;
      renderSessions();
    });
  }

  $("#sess-sort")?.addEventListener("change", (e) => {
    sessSort = e.target.value;
    renderSessions();
  });

  $("#sess-stale-days")?.addEventListener("change", (e) => {
    sessStaleDays = Number(e.target.value) || 14;
    scanSessions();
  });

  $("#sess-list")?.addEventListener("change", (e) => {
    const id = e.target?.dataset?.sessCheck;
    if (!id) return;
    const it = items.get(id);
    if (!it || it.locked) return;
    it.checked = e.target.checked;
    e.target.closest(".sess-card")?.classList.toggle("sess-card--checked", it.checked);
    refreshTotals();
  });

  $("#sess-list")?.addEventListener("click", (e) => {
    const noteBtn = e.target.closest("[data-sess-note]");
    if (noteBtn) {
      openSessionNoteDialog(noteBtn.dataset.sessNote);
      return;
    }
    const openBtn = e.target.closest("[data-sess-open]");
    if (openBtn && sessReport) {
      const s = (sessReport.sessions || []).find((x) => x.id === openBtn.dataset.sessOpen);
      if (s && s.primary_path && typeof revealItemInDir === "function") {
        revealItemInDir(s.primary_path).catch(() => {});
      }
    }
  });

  const dlg = $("#session-note-dialog");
  if (dlg) {
    for (const chip of dlg.querySelectorAll("[data-sess-tag]")) {
      chip.addEventListener("click", () => chip.classList.toggle("is-active"));
    }
    $("#btn-sess-dlg-save")?.addEventListener("click", () => saveCurrentSessionNote());
    $("#btn-sess-dlg-close")?.addEventListener("click", () => dlg.close());
  }

  $("#btn-open-sessions-from-left")?.addEventListener("click", () => switchTab("sessions"));
