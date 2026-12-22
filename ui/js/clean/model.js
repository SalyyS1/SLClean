// Trạng thái của màn Dọn dẹp: các mục đo được, đang chọn gì, và lần quét/dọn đang chạy.
import { call, env, on } from "../backend.js";
import { parentOf } from "../format.js";

export const items = new Map();
export const scan = { running: false, total: 0, done: 0, cancelled: false, finished: false, building: false };
export const drives = { list: [] };
/** Kết quả lần dọn vừa xong, null khi chưa dọn. */
export const last = { result: null };

let changed = () => {};
export const onChange = (fn) => (changed = fn);
export const touch = () => changed();

/** Mục nhỏ hơn mức này không đáng một dòng; vẫn dọn cùng nhóm nếu thuộc loại an toàn. */
export const SMALL = 1024 * 1024;
const RECYCLE = "recycle-bin";

const locked = (it) => it.needsAdmin && !env.elevated;
export const isLocked = locked;

function fromCatalog(e) {
  return {
    id: e.id, tier: e.safety, group: e.group, label: e.label, note: e.note, path: e.path, paths: e.paths, keepRoot: e.keep_root,
    needsAdmin: e.needs_admin, inUse: e.in_use_by, excludes: e.excludes ?? [], minAge: e.min_age_hours ?? 0,
    bytes: e.bytes ?? 0, shared: e.shared ?? 0, recent: e.recent ?? 0, denied: e.denied ?? 0, measured: e.bytes !== undefined,
    checked: e.safety === "safe" && !(e.needs_admin && !env.elevated),
  };
}

function fromArtifact(a) {
  const project = String(a.project).split("\\").filter(Boolean);
  return {
    id: `artifact:${a.path}`, tier: "rebuild", group: "build", label: project.slice(-2).join("\\"), kind: a.kind, note: a.tool, path: a.path, paths: [a.path],
    keepRoot: false, needsAdmin: false, excludes: [], minAge: 0, bytes: a.bytes, shared: 0, recent: 0, denied: 0, modified: a.modified, measured: true, checked: false,
  };
}

/** Thư mục build nằm trong một thư mục tạm đã được chọn: dung lượng đã tính ở mục đó rồi. */
function covered(it, picked) {
  const p = `${it.path}\\`.toLowerCase();
  return it.group === "build" && picked.some((o) => o.tier !== it.tier && o.paths.some((q) => p.startsWith(`${q}\\`.toLowerCase())));
}

export const chosen = () => {
  const picked = [...items.values()].filter((i) => i.checked && !locked(i) && i.bytes > 0);
  return picked.filter((i) => !covered(i, picked));
};
export const sum = (list) => list.reduce((s, i) => s + i.bytes, 0);
export const lockedBytes = () => sum([...items.values()].filter((i) => locked(i) && i.tier === "safe"));

export async function refreshDrives() {
  drives.list = await call("list_drives").catch(() => drives.list);
  touch();
}

async function measureRecycleBin() {
  const bin = await call("recycle_bin_info").catch(() => null);
  if (bin?.bytes > 0) {
    items.set(RECYCLE, { ...fromCatalog({ id: RECYCLE, safety: "review", group: "bin", label: "", path: "", paths: [], keep_root: true, bytes: bin.bytes }), count: bin.items });
  } else items.delete(RECYCLE);
}

let again = false;
/** Quét lại vì danh sách thư mục vừa đổi; lần quét đang chạy dừng rồi làm lại từ đầu. */
export function rescan() {
  if (scan.cleaning) return;
  if (!scan.running) return void runScan();
  again = true;
  stopScan();
}

export async function runScan() {
  if (scan.running) return;
  items.clear();
  last.result = null;
  Object.assign(scan, { running: true, total: 0, done: 0, cancelled: false, finished: false, building: true });
  touch();
  await Promise.all([
    refreshDrives(),
    measureRecycleBin(),
    call("scan_catalog").catch(() => {}),
    call("scan_artifacts").catch(() => {}).finally(() => (scan.building = false)),
  ]);
  Object.assign(scan, { running: false, finished: !scan.cancelled });
  if (again) {
    again = false;
    return runScan();
  }
  touch();
  if (scan.finished) {
    const snap = [...items.values()].filter((i) => i.bytes > 0 && i.id !== RECYCLE).map((i) => ({
      id: i.id, vi: i.label.vi ?? `${i.label} · ${i.kind}`, en: i.label.en ?? `${i.label} · ${i.kind}`, group: i.group, bytes: i.bytes,
    }));
    call("record_snapshot", { items: snap }).catch(() => {});
  }
}

export function stopScan() {
  scan.cancelled = true;
  call("cancel_scan");
}

export function setChecked(list, value) {
  for (const it of list) if (!locked(it)) it.checked = value;
  touch();
}

/** Dọn các mục đã chọn; giữ kết quả ở `last.result`. */
export async function cleanChosen(toTrash) {
  const work = chosen();
  const before = new Map(drives.list.map((d) => [d.mount, d.free]));
  const progress = { done: 0, total: work.length, freed: 0, toTrash };
  last.result = null;
  scan.cleaning = progress;
  touch();
  const stop = await on("clean-progress", (r) => {
    progress.done++;
    progress.freed += r.freed;
    touch();
  });
  const requests = work.filter((i) => i.id !== RECYCLE).map((i) => ({ id: i.id, paths: i.paths, keep_root: i.keepRoot, excludes: i.excludes, min_age_hours: i.minAge }));
  let error = null;
  const results = requests.length ? await call("clean", { items: requests, toTrash }).catch((e) => ((error = e), [])) : [];
  if (work.some((i) => i.id === RECYCLE)) {
    const bin = await call("empty_recycle_bin").catch((e) => ((error = e), null));
    if (bin) {
      progress.freed += bin.bytes;
      items.delete(RECYCLE);
    }
  }
  stop();
  const stuck = [];
  for (const r of results) {
    const it = items.get(r.id);
    if (!it) continue;
    if (r.skipped > 0 || r.error) {
      stuck.push({ item: it, skipped: r.skipped, error: r.error });
      it.bytes = Math.max(0, it.bytes - r.freed);
    } else items.delete(r.id);
    it.checked = false;
  }
  if (toTrash) await measureRecycleBin();
  await refreshDrives();
  scan.cleaning = null;
  last.result = { freed: progress.freed, toTrash, stuck, error, drives: drives.list.filter((d) => before.has(d.mount) && d.free - before.get(d.mount) > SMALL).map((d) => ({ mount: d.mount, before: before.get(d.mount), after: d.free })) };
  touch();
}

export function listen() {
  on("catalog-start", (entries) => {
    scan.total = entries.length;
    for (const e of entries) items.set(e.id, fromCatalog(e));
    touch();
  });
  on("catalog-progress", (p) => {
    const it = items.get(p.id);
    if (it && !it.measured) it.bytes = p.bytes;
    touch();
  });
  on("catalog-item", (e) => {
    const old = items.get(e.id);
    items.set(e.id, { ...fromCatalog(e), checked: old ? old.checked : e.safety === "safe" });
    scan.done++;
    touch();
  });
  on("artifact-found", (a) => {
    // Màn Ứng dụng và CLI không phát sự kiện này; chỉ nhận trong lúc đang quét ở đây.
    if (scan.running && a.bytes >= SMALL) items.set(`artifact:${a.path}`, fromArtifact(a));
    touch();
  });
}

export const folderOf = (it) => (it.paths.length > 1 ? it.path : it.paths[0] ?? parentOf(it.path));
