//! Xoá nội dung đã chọn và báo cáo từng mục: giải phóng bao nhiêu byte, bao nhiêu file
//! bị bỏ qua (đang mở / không có quyền). Chế độ Thùng rác dùng crate `trash`; chế độ
//! xoá thẳng đi từng file để một file kẹt không làm hỏng cả mục. Một mục có thể gồm
//! nhiều thư mục (profile trình duyệt gom Cache, Code Cache, GPUCache…).

use crate::disk_entries::file_facts;
use crate::sizer::{cutoff, path_key};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Deserialize)]
pub struct CleanItem {
    pub id: String,
    pub paths: Vec<PathBuf>,
    /// true: xoá bên trong, giữ thư mục gốc. false: xoá cả thư mục gốc.
    pub keep_root: bool,
    /// Thư mục con thuộc mục khác hoặc đang có app chạy bên trong: không đụng tới.
    #[serde(default)]
    pub excludes: Vec<PathBuf>,
    /// Giữ file tạo/sửa trong ngần này giờ (thư mục tạm: có thể đang được dùng).
    #[serde(default)]
    pub min_age_hours: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct CleanResult {
    pub id: String,
    pub freed: u64,
    pub removed: u64,
    pub skipped: u64,
    /// Mục cố ý giữ lại theo quy tắc (còn mới, thuộc mục khác); không phải lỗi.
    pub kept: u64,
    pub error: Option<String>,
}

/// Thư mục con của Program Files thuộc Windows, Microsoft hoặc runtime dùng chung: không bao
/// giờ xoá và không bao giờ coi là "thư mục thừa". App của hãng thứ ba nằm ngoài danh sách này.
pub const PROGRAM_FILES_KEEP: &[&str] = &[
    "common files", "internet explorer", "windows defender", "windows defender advanced threat protection", "windows mail",
    "windows media player", "windows multimedia platform", "windows nt", "windows photo viewer", "windows portable devices",
    "windows security", "windows sidebar", "windowsapps", "windowspowershell", "modifiablewindowsapps", "msbuild", "dotnet",
    "reference assemblies", "microsoft", "microsoft sdks", "microsoft visual studio", "microsoft sql server", "microsoft.net",
    "microsoft xna", "microsoft update health tools", "microsoft gameinput", "microsoft office", "uninstall information",
    "installshield installation information", "application verifier", "windows kits", "package cache", "packagemanagement",
    "intel", "nvidia corporation", "amd", "realtek", "hp", "dell", "lenovo", "asus", "google", "mozilla maintenance service",
    "bonjour", "java", "eclipse adoptium", "common", "rempl", "wsl", "git", "nodejs", "python", "go", "rust",
];

fn lower(p: &Path) -> String {
    p.to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase()
        .trim_end_matches('\\')
        .to_string()
}

/// Hai danh sách đường dẫn (chữ thường) suy từ biến môi trường: `exact` là các gốc chỉ được
/// bảo vệ đúng chính nó (Program Files, ProgramData, home, AppData\Local…); `prefix` là các cây
/// bị bảo vệ toàn bộ (System32, .ssh, thư mục Windows/runtime trong Program Files…).
fn guard_lists() -> (Vec<String>, Vec<String>) {
    let env = |k: &str| std::env::var_os(k).map(|v| lower(Path::new(&v)));
    let mut exact: Vec<String> = Vec::new();
    let mut prefix: Vec<String> = Vec::new();
    if let Some(sr) = env("SystemRoot") {
        exact.push(sr.clone());
        for s in ["system32", "syswow64", "winsxs", "boot", "fonts", "servicing"] {
            prefix.push(format!("{sr}\\{s}"));
        }
    }
    // Program Files: gốc và các thư mục Windows/runtime dùng chung được bảo vệ; thư mục app của
    // hãng thứ ba thì không, để dọn được thư mục cài còn sót sau khi gỡ (tab Thư mục thừa).
    for k in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Some(p) = env(k) {
            exact.push(p.clone());
            for s in PROGRAM_FILES_KEEP {
                prefix.push(format!("{p}\\{s}"));
            }
        }
    }
    if let Some(pd) = env("ProgramData") {
        exact.push(pd);
    }
    if let Some(h) = dirs::home_dir() {
        let h = lower(&h);
        exact.push(h.clone());
        for sub in [
            "appdata", "appdata\\local", "appdata\\roaming", "appdata\\locallow", "documents", "desktop", "downloads",
            "pictures", "videos", "music", "onedrive", ".claude", ".codex", ".cargo", ".gradle", ".m2", ".rustup", ".nuget",
            ".vscode", ".cursor", ".gemini", ".config", "go", "source", "appdata\\local\\programs", "appdata\\local\\microsoft",
        ] {
            exact.push(format!("{h}\\{sub}"));
        }
        for sub in [".ssh", ".gnupg", "appdata\\local\\microsoft\\windowsapps"] {
            prefix.push(format!("{h}\\{sub}"));
        }
    }
    (exact, prefix)
}

/// Cache/log/dump dưới %SystemRoot% mà danh mục được phép dọn (khi chạy admin). Mọi thứ khác
/// dưới %SystemRoot% vẫn bị chặn. Đường dẫn tương đối, chữ thường, phân cách `\`.
const SYSTEM_ROOT_CLEANABLE: &[&str] = &[
    "temp",
    "softwaredistribution\\download",
    "softwaredistribution\\deliveryoptimization",
    "serviceprofiles\\networkservice\\appdata\\local\\microsoft\\windows\\deliveryoptimization\\cache",
    "logs\\cbs",
    "livekernelreports",
    "minidump",
    "memory.dmp",
];

/// `path` nằm trong (hoặc chính là) một vị trí của `SYSTEM_ROOT_CLEANABLE`.
fn is_cleanable_system_cache(path: &Path) -> bool {
    let Some(sr) = std::env::var_os("SystemRoot").map(|v| lower(Path::new(&v))) else { return false };
    let target = lower(path);
    SYSTEM_ROOT_CLEANABLE.iter().any(|rel| {
        let base = format!("{sr}\\{rel}");
        target == base || target.starts_with(&format!("{base}\\"))
    })
}

/// Thư mục tạm hoặc phần còn lại sau nâng cấp Windows nằm ngay dưới gốc ổ (`D:\tmp`,
/// `C:\Windows.old`). Danh mục liệt kê chúng nên phải dọn được; tên khác ở gốc ổ vẫn bị chặn.
fn is_known_drive_root_temp(path: &Path) -> bool {
    let at_root = path.is_absolute() && path.parent().is_some_and(|p| p.parent().is_none());
    let named = path.file_name().is_some_and(|n| crate::catalog_dynamic::is_drive_root_temp_name(&n.to_string_lossy()));
    at_root && named && !guard_lists().0.contains(&lower(path))
}

/// Đường dẫn không bao giờ được xoá dù UI gửi gì: gốc ổ đĩa và một cấp dưới gốc, thư mục
/// Windows/Program Files/ProgramData, thư mục home và các thư mục con chuẩn, tool home
/// (.cargo, .gradle, .claude…), app đã cài (Local\Programs, WindowsApps). Tất cả suy từ biến
/// môi trường, không ghi cứng theo máy.
pub(crate) fn is_protected(path: &Path) -> bool {
    if crate::big_files::is_managed_vhdx(path) {
        return true;
    }
    // `is_root_like` chặn cả cây %SystemRoot%; chỉ các cache hệ thống trong danh mục được mở.
    if is_root_like(path) && !is_cleanable_system_cache(path) && !is_known_drive_root_temp(path) {
        return true;
    }
    let target = lower(path);
    let (_, prefix) = guard_lists();
    prefix.iter().any(|p| target == *p || target.starts_with(&format!("{p}\\")))
}

/// Đường dẫn là một "gốc" chứ không thể là thư mục cài của app nào: gốc ổ đĩa, một cấp dưới gốc
/// (C:\Windows, C:\Program Files), các gốc trong `exact`, và mọi thứ dưới %SystemRoot%. Khác
/// `is_protected` ở chỗ thư mục runtime trong Program Files (nodejs, Git, Java…) vẫn là thư mục
/// cài hợp lệ để đo và đối chiếu, dù không bao giờ được xoá.
pub(crate) fn is_root_like(path: &Path) -> bool {
    if !path.is_absolute() {
        return true;
    }
    // Trên Windows `C:\Windows` có 3 component: tiền tố `C:`, gốc `\`, tên.
    // Trên Unix `/usr` có 2 component: gốc `/`, tên.
    #[cfg(windows)]
    let max_root_components = 3;
    #[cfg(not(windows))]
    let max_root_components = 2;
    if path.components().count() <= max_root_components {
        return true;
    }
    let target = lower(path);
    let (exact, _) = guard_lists();
    if exact.iter().any(|p| *p == target) {
        return true;
    }
    std::env::var_os("SystemRoot").map(|v| lower(Path::new(&v))).map(|sr| target.starts_with(&format!("{sr}\\"))).unwrap_or(false)
}

fn clear_readonly(path: &Path) {
    if let Ok(meta) = fs::symlink_metadata(path) {
        let mut perm = meta.permissions();
        if perm.readonly() {
            perm.set_readonly(false);
            let _ = fs::set_permissions(path, perm);
        }
    }
}

fn remove_file_retry(path: &Path) -> bool {
    if fs::remove_file(path).is_ok() {
        return true;
    }
    clear_readonly(path);
    fs::remove_file(path).is_ok()
}

/// Quy tắc giữ lại trong lúc xoá, trùng với quy tắc lúc đo (`sizer::Rules`).
#[derive(Default)]
struct Guard {
    excludes: HashSet<String>,
    cutoff: Option<u64>,
}

impl Guard {
    fn of(item: &CleanItem) -> Guard {
        Guard { excludes: item.excludes.iter().map(|p| path_key(p)).collect(), cutoff: cutoff(item.min_age_hours) }
    }

    fn is_empty(&self) -> bool {
        self.excludes.is_empty() && self.cutoff.is_none()
    }

    fn excluded(&self, path: &Path) -> bool {
        !self.excludes.is_empty() && self.excludes.contains(&path_key(path))
    }

    fn too_recent(&self, meta: &fs::Metadata) -> bool {
        let secs = |t: std::io::Result<SystemTime>| t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        self.cutoff.is_some_and(|c| secs(meta.created()).max(secs(meta.modified())) > c)
    }
}

#[derive(Clone, Copy, Default)]
struct Tally {
    freed: u64,
    removed: u64,
    skipped: u64,
    kept: u64,
}

impl Tally {
    fn add(&mut self, o: Tally) {
        self.freed += o.freed;
        self.removed += o.removed;
        self.skipped += o.skipped;
        self.kept += o.kept;
    }
}

/// Xoá thẳng một cây thư mục (không đi theo symlink/junction).
fn remove_tree(path: &Path, guard: &Guard) -> Tally {
    let skipped = Tally { skipped: 1, ..Tally::default() };
    let kept = Tally { kept: 1, ..Tally::default() };
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(_) => return skipped,
    };
    if guard.excluded(path) {
        return kept;
    }
    let recent = guard.too_recent(&meta);
    if meta.file_type().is_symlink() {
        if recent {
            return kept;
        }
        // Junction/symlink: chỉ bỏ liên kết, không đụng đích. Junction thư mục cần remove_dir.
        let ok = fs::remove_dir(path).is_ok() || remove_file_retry(path);
        return if ok { Tally { removed: 1, ..Tally::default() } } else { skipped };
    }
    if !meta.is_dir() {
        if recent {
            return kept;
        }
        // Ổ chỉ trống thêm khi tên cuối cùng của file mất đi; hỏi trước khi xoá.
        let freed = match file_facts(path) {
            Some(f) if f.links > 1 => 0,
            Some(f) => f.allocated,
            None => meta.len(),
        };
        return if remove_file_retry(path) { Tally { freed, removed: 1, ..Tally::default() } } else { skipped };
    }
    let entries = match fs::read_dir(path) {
        Ok(it) => it,
        Err(_) => return skipped,
    };
    let mut t = Tally::default();
    for entry in entries.flatten() {
        t.add(remove_tree(&entry.path(), guard));
    }
    if t.skipped == 0 && t.kept == 0 {
        if recent {
            // Thư mục vừa tạo, app có thể sắp ghi vào.
            t.kept += 1;
            return t;
        }
        clear_readonly(path);
        if fs::remove_dir(path).is_ok() {
            t.removed += 1;
        } else {
            t.skipped += 1;
        }
    }
    t
}

/// Thùng rác nhận nguyên thư mục, nên phải tách ra những cây con không chứa gì cần giữ.
/// Trả true khi cả `path` xoá được; nếu không, các phần xoá được nằm trong `out`.
fn split_removable(path: &Path, guard: &Guard, out: &mut Vec<PathBuf>, kept: &mut u64) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else { return false };
    if guard.excluded(path) {
        *kept += 1;
        return false;
    }
    let recent = guard.too_recent(&meta);
    if !meta.is_dir() || meta.file_type().is_symlink() {
        *kept += recent as u64;
        return !recent;
    }
    let mut whole = fs::read_dir(path).is_ok();
    let mut free = Vec::new();
    for c in children(path) {
        if split_removable(&c, guard, out, kept) {
            free.push(c);
        } else {
            whole = false;
        }
    }
    if whole && !recent {
        return true;
    }
    out.extend(free);
    false
}

fn children(path: &Path) -> Vec<PathBuf> {
    fs::read_dir(path).map(|it| it.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

/// Phòng thủ nhiều lớp: con trực tiếp của một gốc được phép vẫn có thể là đường dẫn bảo vệ (khi
/// biến môi trường đặt tool home hay Program Files ở chỗ lạ). Trả danh sách còn lại và số bị loại.
fn drop_protected(mut targets: Vec<PathBuf>) -> (Vec<PathBuf>, u64) {
    let before = targets.len();
    targets.retain(|t| !is_protected(t));
    let refused = (before - targets.len()) as u64;
    (targets, refused)
}

/// Số byte thật sự rời ổ khi đưa `t` vào Thùng rác. Junction/symlink chỉ là liên kết: Thùng rác
/// nhận chính liên kết, không nhận đích, nên không được đếm dung lượng của đích.
fn trash_size(t: &Path) -> u64 {
    match fs::symlink_metadata(t) {
        Ok(m) if m.file_type().is_symlink() => 0,
        Ok(m) if m.is_dir() => crate::sizer::dir_stats(t, &std::sync::atomic::AtomicBool::new(false)).bytes,
        Ok(m) => file_facts(t).map(|f| f.allocated).unwrap_or(m.len()),
        Err(_) => 0,
    }
}

fn clean_path(root: &Path, keep_root: bool, guard: &Guard, to_trash: bool, res: &mut CleanResult) {
    if is_protected(root) {
        res.error = Some("protected".into());
        return;
    }
    if !root.exists() {
        return;
    }
    let (mut targets, refused) = drop_protected(if keep_root { children(root) } else { vec![root.to_path_buf()] });
    if refused > 0 {
        res.skipped += refused;
        res.error.get_or_insert_with(|| "protected".into());
    }
    if to_trash {
        if !guard.is_empty() {
            let mut parts = Vec::new();
            for t in targets {
                if split_removable(&t, guard, &mut parts, &mut res.kept) {
                    parts.push(t);
                }
            }
            targets = parts;
        }
        for t in &targets {
            let size = trash_size(t);
            match trash::delete(t) {
                Ok(()) => {
                    res.freed += size;
                    res.removed += 1;
                }
                Err(e) => {
                    res.skipped += 1;
                    if res.error.is_none() {
                        res.error = Some(format!("trash: {e}"));
                    }
                }
            }
        }
    } else {
        for t in &targets {
            let t = remove_tree(t, guard);
            res.freed += t.freed;
            res.removed += t.removed;
            res.skipped += t.skipped;
            res.kept += t.kept;
        }
    }
}

/// Dọn một mục. `error` là mã ngắn để UI dịch: "protected", "missing", "skipped", "trash: …".
pub fn clean_one(item: &CleanItem, to_trash: bool) -> CleanResult {
    let mut res = CleanResult { id: item.id.clone(), freed: 0, removed: 0, skipped: 0, kept: 0, error: None };
    if item.paths.iter().any(|p| is_protected(p)) {
        res.error = Some("protected".into());
        return res;
    }
    if !item.paths.iter().any(|p| p.exists()) {
        res.error = Some("missing".into());
        return res;
    }
    let guard = Guard::of(item);
    for p in &item.paths {
        clean_path(p, item.keep_root, &guard, to_trash, &mut res);
    }
    if res.skipped > 0 && res.error.is_none() {
        res.error = Some("skipped".into());
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dung lượng cấp phát của b.bin; hai file nhỏ còn lại chiếm 0 hoặc một cluster tuỳ ổ.
    const B: u64 = 65_536;

    /// Cây mẫu: root/a.txt (5B), root/sub/b.bin (64 KB, read-only), root/sub/deep/c (3B).
    fn make_tree(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("slclean-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sub/deep")).unwrap();
        fs::write(root.join("a.txt"), b"hello").unwrap();
        fs::write(root.join("sub/b.bin"), vec![0u8; B as usize]).unwrap();
        let mut p = fs::metadata(root.join("sub/b.bin")).unwrap().permissions();
        p.set_readonly(true);
        fs::set_permissions(root.join("sub/b.bin"), p).unwrap();
        fs::write(root.join("sub/deep/c"), b"abc").unwrap();
        root
    }

    fn item(paths: Vec<PathBuf>, keep_root: bool) -> CleanItem {
        CleanItem { id: "t".into(), paths, keep_root, excludes: vec![], min_age_hours: 0 }
    }

    #[test]
    fn keep_root_empties_folder_but_leaves_it() {
        let root = make_tree("keep");
        let before = trash_size(&root);
        let res = clean_one(&item(vec![root.clone()], true), false);
        assert_eq!(res.freed, before, "{res:?}");
        assert!(res.freed >= B, "{res:?}");
        assert_eq!(res.skipped, 0, "{res:?}");
        assert!(res.error.is_none(), "{res:?}");
        assert!(root.exists());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        fs::remove_dir(&root).unwrap();
    }

    #[test]
    fn full_delete_removes_root_too() {
        let root = make_tree("full");
        let before = trash_size(&root);
        let res = clean_one(&item(vec![root.clone()], false), false);
        assert_eq!(res.freed, before, "{res:?}");
        assert!(res.freed >= B, "{res:?}");
        assert!(!root.exists());
    }

    #[test]
    fn multi_path_item_cleans_every_path() {
        let a = make_tree("multi-a");
        let b = make_tree("multi-b");
        let res = clean_one(&item(vec![a.clone(), b.clone()], true), false);
        assert!(res.freed >= 2 * B, "{res:?}");
        assert!(a.exists() && b.exists());
        let _ = fs::remove_dir_all(&a);
        let _ = fs::remove_dir_all(&b);
    }

    fn age(path: &Path, days: u64) {
        let then = SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
        let times = fs::FileTimes::new().set_modified(then);
        #[cfg(windows)]
        let times = std::os::windows::fs::FileTimesExt::set_created(times, then);
        let mut o = fs::File::options();
        o.write(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::custom_flags(&mut o, 0x0200_0000);
        o.open(path).unwrap().set_times(times).unwrap();
    }

    /// Thư mục tạm giả: old/x cũ, mix có một file cũ và một file mới, other là mục khác.
    fn temp_like(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("slclean-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for d in ["old", "mix", "other"] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        for f in ["old/x", "mix/stale", "mix/fresh", "other/y"] {
            fs::write(root.join(f), vec![0u8; B as usize]).unwrap();
        }
        for p in ["old/x", "mix/stale", "other/y", "old", "mix", "other"] {
            age(&root.join(p), 3);
        }
        root
    }

    #[test]
    fn recent_files_and_nested_entries_survive() {
        let root = temp_like("guard");
        let it = CleanItem { id: "t".into(), paths: vec![root.clone()], keep_root: true, excludes: vec![root.join("OTHER")], min_age_hours: 24 };
        let rules = crate::sizer::Rules { excludes: &it.excludes, min_age_hours: 24, check_links: false };
        let promised = crate::sizer::measure(&root, &rules, &std::sync::atomic::AtomicBool::new(false), |_| {});
        let res = clean_one(&it, false);
        assert_eq!(res.freed, 2 * B, "{res:?}");
        assert_eq!(res.freed, promised.bytes, "the scan must promise exactly what cleaning frees");
        assert!(res.error.is_none() && res.kept > 0, "{res:?}");
        assert!(!root.join("old").exists() && !root.join("mix/stale").exists());
        assert!(root.join("mix/fresh").exists() && root.join("other/y").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn trash_mode_splits_around_what_must_stay() {
        let root = temp_like("split");
        let guard = Guard { excludes: [path_key(&root.join("other"))].into(), cutoff: cutoff(24) };
        let (mut parts, mut kept) = (Vec::new(), 0);
        for c in children(&root) {
            if split_removable(&c, &guard, &mut parts, &mut kept) {
                parts.push(c);
            }
        }
        parts.sort();
        assert_eq!(parts, vec![root.join("mix").join("stale"), root.join("old")]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn deleting_one_hard_link_frees_nothing() {
        let root = std::env::temp_dir().join(format!("slclean-test-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("store")).unwrap();
        fs::write(root.join("used"), vec![0u8; B as usize]).unwrap();
        fs::hard_link(root.join("used"), root.join("store/pkg")).unwrap();
        let res = clean_one(&item(vec![root.join("store")], true), false);
        assert_eq!((res.freed, res.removed), (0, 1), "{res:?}");
        assert!(root.join("used").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn only_known_temp_names_are_cleanable_at_a_drive_root() {
        for ok in [r"D:\tmp", r"C:\Windows.old", r"C:\$WINDOWS.~BT", r"D:\tmp\x"] {
            assert!(!is_protected(Path::new(ok)), "{ok}");
        }
        for no in [r"D:\Project", r"C:\Users", r"D:\", r"C:\$Recycle.Bin", r"C:\System Volume Information"] {
            assert!(is_protected(Path::new(no)), "{no}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn locked_file_is_skipped_not_fatal() {
        let root = make_tree("locked");
        // Rust mở file với share mode đầy đủ nên xoá vẫn được; khoá thật bằng share_mode(0).
        use std::os::windows::fs::OpenOptionsExt;
        let held = fs::File::options().read(true).share_mode(0).open(root.join("sub/deep/c")).unwrap();
        let res = clean_one(&item(vec![root.clone()], false), false);
        drop(held);
        assert!(res.skipped >= 1, "{res:?}");
        assert_eq!(res.error.as_deref(), Some("skipped"), "{res:?}");
        assert!(root.join("sub/deep/c").exists());
        assert!(!root.join("a.txt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn protected_children_are_dropped_from_targets() {
        let home = dirs::home_dir().unwrap();
        let free = std::env::temp_dir().join("slclean-free-child");
        let (kept, refused) = drop_protected(vec![free.clone(), home.join(".ssh"), home.join(".ssh/id_ed25519"), home.join("AppData")]);
        assert_eq!(kept, vec![free]);
        assert_eq!(refused, 3);
    }

    #[cfg(windows)]
    #[test]
    fn trash_size_does_not_count_a_junction_target() {
        let root = make_tree("junction-size");
        let link = std::env::temp_dir().join(format!("slclean-test-junction-{}", std::process::id()));
        let _ = fs::remove_dir(&link);
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&root)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if ok {
            assert_eq!(trash_size(&link), 0);
            assert!(trash_size(&root) >= B);
            fs::remove_dir(&link).unwrap();
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn protected_paths_are_refused() {
        #[cfg(windows)]
        {
            let sr = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
            for p in [r"C:\".to_string(), sr.clone(), format!("{sr}\\System32"), format!("{sr}\\System32\\drivers"), pf.clone(), format!("{pf}\\Google"), format!("{pf}\\Common Files\\x"), "relative\\path".into()] {
                assert!(is_protected(Path::new(&p)), "{p}");
            }
            // Thư mục app hãng thứ ba trong Program Files phải dọn được (thư mục thừa sau khi gỡ).
            assert!(!is_protected(Path::new(&format!("{pf}\\Some Vendor App"))));
            // Thư mục runtime trong Program Files không xoá được nhưng vẫn là thư mục cài để đo.
            assert!(is_protected(Path::new(&format!("{pf}\\nodejs"))));
            assert!(!is_root_like(Path::new(&format!("{pf}\\nodejs"))));
            assert!(!is_root_like(Path::new(&format!("{pf}\\Git"))));
            for p in [pf.clone(), sr.clone(), format!("{sr}\\System32"), format!("{sr}\\Installer\\x"), r"C:\".to_string()] {
                assert!(is_root_like(Path::new(&p)), "{p}");
            }
            assert!(!is_protected(Path::new(r"D:\Project\x\node_modules")));
            // Cache hệ thống trong danh mục dọn được (khi admin); phần còn lại của %SystemRoot% thì không.
            for ok in ["Temp", "Temp\\x.tmp", "SoftwareDistribution\\Download", "Logs\\CBS", "LiveKernelReports", "Minidump", "MEMORY.DMP"] {
                assert!(!is_protected(Path::new(&format!("{sr}\\{ok}"))), "{ok}");
            }
            for no in ["", "Temp2", "SoftwareDistribution", "Logs", "Installer", "System32\\config", "WinSxS", "MEMORY.DMP.bak"] {
                assert!(is_protected(Path::new(&format!("{sr}\\{no}"))), "{no}");
            }
        }
        assert!(is_protected(Path::new("relative/path")));
        let home = dirs::home_dir().unwrap();
        assert!(is_protected(&home));
        assert!(is_protected(&home.join("AppData/Local")));
        assert!(is_protected(&home.join(".cargo")));
        assert!(is_protected(&home.join(".ssh/keys")));
        assert!(!is_protected(&home.join("AppData/Local/Temp")));
        assert!(!is_protected(&home.join(".cargo/registry/cache")));
        assert!(is_protected(Path::new(r"D:\WSL\Ubuntu\ext4.vhdx")));
        assert!(is_protected(Path::new(r"C:\Users\x\AppData\Local\Docker\wsl\disk\docker_data.vhdx")));
        let res = clean_one(&item(vec![home.clone()], true), false);
        assert_eq!(res.removed, 0);
        assert_eq!(res.error.as_deref(), Some("protected"));
    }
}
