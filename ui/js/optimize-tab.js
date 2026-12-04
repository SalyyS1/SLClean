// Optimize tab: native RAM reducer (Mem Reduct), Windows 11 shell/privacy/performance tweaks
// (Windhawk / Winhance / WinUtil), and live process + file-lock inspector (System Informer).
"use strict";

let optTweaks = [];
let optTweakCat = "all";
let optProcesses = [];
let optMemTimer = null;

async function refreshMemoryStats() {
  try {
    const m = await invoke("memory_stats");
    const pct = Number(m.used_pct || 0);
    const high = pct >= 82;

    const railPill = $("#rail-ram-pill");
    if (railPill) {
      railPill.hidden = false;
      $("#rail-ram-pct").textContent = `${pct.toFixed(1)}%`;
      $("#rail-ram-used").textContent = `${fmtBytes(m.used_phys_bytes)} / ${fmtBytes(m.total_phys_bytes)}`;
      const rFill = $("#rail-ram-fill");
      rFill.style.setProperty("--ram-pct", `${Math.min(100, pct).toFixed(1)}%`);
      rFill.classList.toggle("is-high", high);
    }

    if ($("#opt-hero")) {
      $("#opt-hero").textContent = `${pct.toFixed(1)}% RAM`;
      $("#opt-ram-used").textContent = `${t("opt.used")}: ${fmtBytes(m.used_phys_bytes)}`;
      $("#opt-ram-avail").textContent = `${t("opt.avail")}: ${fmtBytes(m.avail_phys_bytes)}`;
      $("#opt-ram-total").textContent = `${t("opt.total")}: ${fmtBytes(m.total_phys_bytes)}`;
      const fill = $("#opt-ram-fill");
      if (fill) {
        fill.style.setProperty("--ram-pct", `${Math.min(100, pct).toFixed(1)}%`);
        fill.classList.toggle("is-high", high);
      }
    }
  } catch {
    // Keep silent if backend is busy.
  }
}

async function runReduceMemory() {
  const purgeStandby = $("#opt-purge-standby") ? $("#opt-purge-standby").checked : true;
  const btns = [$("#btn-reduce-ram"), $("#btn-rail-ram-trim")].filter(Boolean);
  for (const b of btns) b.disabled = true;
  try {
    const res = await invoke("reduce_memory", { purgeStandby });
    await refreshMemoryStats();
    const msg = res.freed_bytes > 0
      ? t("opt.ramFreed", { b: fmtBytes(res.freed_bytes), n: res.trimmed_processes })
      : t("opt.ramTrimmed", { n: res.trimmed_processes });
    toast(msg);
  } catch (err) {
    toast(String(err));
  } finally {
    for (const b of btns) b.disabled = false;
  }
}

function renderTweaks() {
  const list = $("#opt-tweaks-list");
  if (!list) return;
  list.innerHTML = "";
  const shown = optTweaks.filter((tw) => optTweakCat === "all" || tw.category === optTweakCat);
  for (const b of document.querySelectorAll("[data-tweak-cat]")) {
    b.classList.toggle("is-active", b.dataset.tweakCat === optTweakCat);
  }
  for (const tw of shown) {
    const li = document.createElement("li");
    li.className = `tweak-item${tw.enabled ? " is-on" : ""}`;
    li.dataset.tweakId = tw.id;
    const badge = tw.recommended
      ? `<b class="tag tag--safe">${esc(t("opt.recommended"))}</b>`
      : "";
    li.innerHTML = `
      <div class="tweak-item__body">
        <div class="tweak-item__title">${esc(L(tw.title))}${badge}</div>
        <div class="tweak-item__note">${esc(L(tw.note))}</div>
      </div>
      <label class="switch" title="${esc(L(tw.title))}">
        <input type="checkbox" ${tw.enabled ? "checked" : ""}>
        <span class="switch__track"></span>
      </label>`;
    const chk = li.querySelector("input");
    chk.addEventListener("change", async () => {
      chk.disabled = true;
      try {
        const updated = await invoke("set_system_tweak", { id: tw.id, enabled: chk.checked });
        tw.enabled = updated.enabled;
        li.classList.toggle("is-on", tw.enabled);
        toast(tw.enabled ? t("opt.tweakOn", { name: L(tw.title) }) : t("opt.tweakOff", { name: L(tw.title) }));
      } catch (err) {
        chk.checked = !chk.checked;
        toast(actionErrorText(err));
      } finally {
        chk.disabled = false;
      }
    });
    list.appendChild(li);
  }
}

async function loadTweaks() {
  try {
    optTweaks = await invoke("list_system_tweaks");
    renderTweaks();
  } catch (err) {
    toast(String(err));
  }
}

async function applyRecommendedTweaks() {
  const targets = optTweaks.filter((tw) => tw.recommended && !tw.enabled);
  if (!targets.length) {
    toast(t("opt.recommendedDone"));
    return;
  }
  let applied = 0;
  for (const tw of targets) {
    try {
      const updated = await invoke("set_system_tweak", { id: tw.id, enabled: true });
      tw.enabled = updated.enabled;
      applied++;
    } catch {
      // Skip items requiring extra privileges if non-elevated.
    }
  }
  renderTweaks();
  toast(t("opt.recommendedApplied", { n: applied }));
}

async function runMaintenance(action) {
  try {
    await invoke("run_maintenance_action", { action });
    toast(t(`opt.action.${action}`));
  } catch (err) {
    toast(String(err));
  }
}

function renderProcesses() {
  const tbody = $("#opt-proc-body");
  if (!tbody) return;
  tbody.innerHTML = "";
  for (const p of optProcesses) {
    const tr = document.createElement("tr");
    tr.innerHTML = `
      <td><b>${esc(p.name)}</b><div class="tweak-item__note">${esc(p.exe_path || "")}</div></td>
      <td class="mono">${p.pid}</td>
      <td class="mono">${fmtBytes(p.memory_bytes)}</td>
      <td class="mono">${Number(p.cpu_pct || 0).toFixed(1)}%</td>
      <td>${p.protected_system
        ? `<span class="tag tag--component">${esc(t("opt.procSystem"))}</span>`
        : `<button type="button" class="btn btn--sm btn--danger-soft" data-kill-pid="${p.pid}">${esc(t("opt.procEnd"))}</button>`}</td>`;
    const btn = tr.querySelector("[data-kill-pid]");
    if (btn) {
      btn.addEventListener("click", async () => {
        const ok = await ask({
          title: t("opt.killTitle", { name: p.name, pid: p.pid }),
          body: t("opt.killBody"),
          ok: t("opt.procEnd"),
        });
        if (!ok.ok) return;
        try {
          await invoke("terminate_process", { pid: p.pid });
          toast(t("opt.killed", { name: p.name }));
          await loadProcesses();
          await refreshMemoryStats();
        } catch (err) {
          toast(String(err));
        }
      });
    }
    tbody.appendChild(tr);
  }
}

async function loadProcesses() {
  try {
    optProcesses = await invoke("list_top_processes", { limit: 20 });
    renderProcesses();
  } catch (err) {
    toast(String(err));
  }
}

async function checkFileLocks(rawPath) {
  const target = (rawPath || $("#opt-lock-path")?.value || "").trim();
  if (!target) return;
  const out = $("#opt-lock-results");
  if (!out) return;
  out.innerHTML = "";
  try {
    const locks = await invoke("find_locking_processes", { path: target });
    if (!locks.length) {
      out.innerHTML = `<p class="tweak-item__note">${esc(t("opt.noLocks"))}</p>`;
      return;
    }
    for (const lk of locks) {
      const div = document.createElement("div");
      div.className = "winget-row";
      div.innerHTML = `
        <div class="winget-row__info">
          <strong>${esc(lk.name || "PID " + lk.pid)}</strong>
          <span class="winget-row__ver">PID ${lk.pid} - ${esc(lk.app_type)}</span>
        </div>
        <button type="button" class="btn btn--sm btn--danger-soft">${esc(t("opt.procEnd"))}</button>`;
      div.querySelector("button").addEventListener("click", async () => {
        try {
          await invoke("terminate_process", { pid: lk.pid });
          toast(t("opt.killed", { name: lk.name || String(lk.pid) }));
          await checkFileLocks(target);
        } catch (err) {
          toast(String(err));
        }
      });
      out.appendChild(div);
    }
  } catch (err) {
    out.innerHTML = `<p class="tweak-item__note">${esc(String(err))}</p>`;
  }
}

async function loadOptimizeTab() {
  await Promise.all([refreshMemoryStats(), loadTweaks(), loadProcesses()]);
  if (!optMemTimer) {
    optMemTimer = setInterval(() => {
      if (!document.hidden) refreshMemoryStats();
    }, 5000);
  }
}

$("#btn-reduce-ram")?.addEventListener("click", runReduceMemory);
$("#btn-rail-ram-trim")?.addEventListener("click", runReduceMemory);
$("#btn-opt-refresh")?.addEventListener("click", loadOptimizeTab);
$("#btn-tweak-recommended")?.addEventListener("click", applyRecommendedTweaks);
$("#btn-maint-dns")?.addEventListener("click", () => runMaintenance("flush_dns"));
$("#btn-maint-explorer")?.addEventListener("click", () => runMaintenance("restart_explorer"));
$("#btn-maint-power")?.addEventListener("click", () => runMaintenance("high_perf_power"));
$("#btn-lock-check")?.addEventListener("click", () => checkFileLocks());
$("#btn-lock-pick")?.addEventListener("click", async () => {
  try {
    const picked = await invoke("pick_file_path", { title: t("opt.pickLockTitle") });
    if (picked && $("#opt-lock-path")) {
      $("#opt-lock-path").value = picked;
      await checkFileLocks(picked);
    }
  } catch (err) {
    toast(String(err));
  }
});

for (const b of document.querySelectorAll("[data-tweak-cat]")) {
  b.addEventListener("click", () => {
    optTweakCat = b.dataset.tweakCat;
    renderTweaks();
  });
}

onTabFirstShow("optimize", loadOptimizeTab);
