//! Danh mục các vị trí cache/tạm đã biết trên Windows. Mục tĩnh (đường dẫn suy từ thư mục
//! chuẩn của Windows) nằm ở `catalog_specs.rs`; mục sinh động theo cấu trúc máy (từng profile
//! trình duyệt, app Electron, sản phẩm JetBrains, thư mục tạm ở gốc ổ đĩa, Steam) ở
//! `catalog_dynamic.rs`. Mỗi mục có mức độ an toàn:
//! - `Safe`: xoá không mất gì, công cụ tự tạo lại (cache gói, cache trình duyệt, temp).
//! - `Rebuild`: xoá được nhưng lần build/chạy sau chậm hơn vì phải tải lại.
//! - `Review`: chứa dữ liệu người dùng có thể muốn giữ (lịch sử phiên AI, backup); không tự tick.

use crate::cleaner::CleanItem;
use crate::entry_owners::Running;
use crate::project_roots::{is_under, native};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Safety {
    Safe,
    Rebuild,
    Review,
}

/// Chuỗi hiển thị hai ngôn ngữ; UI chọn theo ngôn ngữ đang dùng.
#[derive(Clone, Debug, Serialize)]
pub struct Text {
    pub vi: String,
    pub en: String,
}

impl Text {
    pub fn new(vi: impl Into<String>, en: impl Into<String>) -> Self {
        Text { vi: vi.into(), en: en.into() }
    }

    /// Cùng một chuỗi cho cả hai ngôn ngữ (tên riêng, đường dẫn).
    pub fn same(s: impl Into<String>) -> Self {
        let s = s.into();
        Text { vi: s.clone(), en: s }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct CatalogEntry {
    pub id: String,
    /// Nhóm hiển thị: ai, package, editor, browser, app, game, system, temp.
    pub group: String,
    pub label: Text,
    pub note: Text,
    /// Thư mục đại diện để hiển thị và mở trong Explorer.
    pub path: PathBuf,
    /// Các thư mục thật sự bị dọn. Thường là một; profile trình duyệt gom nhiều thư mục cache.
    pub paths: Vec<PathBuf>,
    pub safety: Safety,
    /// Xoá nội dung bên trong nhưng giữ thư mục gốc (đa số cache cần thư mục tồn tại).
    pub keep_root: bool,
    /// Chỉ dọn trọn vẹn được khi app chạy với quyền admin (thư mục hệ thống).
    pub needs_admin: bool,
    /// Thư mục nằm bên trong nhưng không thuộc mục này: đã có mục riêng, đang có app chạy từ đó,
    /// hoặc người dùng đã loại ra. Không đo và không dọn.
    pub excludes: Vec<PathBuf>,
    /// Giữ file tạo/sửa trong ngần này giờ (thư mục tạm); 0 là dọn hết.
    pub min_age_hours: u32,
    /// Kho gói chia sẻ file với dự án qua hardlink, cần đếm số tên của từng file khi đo.
    pub shares_links: bool,
    /// App đang mở và đang dùng mục này; nên đóng trước để dọn được hết.
    pub in_use_by: Option<String>,
}

impl CatalogEntry {
    pub fn to_clean_item(&self) -> CleanItem {
        CleanItem { id: self.id.clone(), paths: self.paths.clone(), keep_root: self.keep_root, excludes: self.excludes.clone(), min_age_hours: self.min_age_hours }
    }
}

/// Các thư mục gốc chuẩn của Windows, lấy từ biến môi trường một lần rồi dùng cho mọi mục.
/// Không có đường dẫn nào ghi cứng theo máy cụ thể.
pub struct Roots {
    pub home: PathBuf,
    pub local: PathBuf,
    pub roaming: PathBuf,
    pub temp: PathBuf,
    /// %SystemRoot%, thường là C:\Windows.
    pub system_root: PathBuf,
    /// %SystemDrive%\, thường là C:\.
    pub system_drive: PathBuf,
    pub program_data: PathBuf,
    /// Gốc của mọi ổ đĩa cố định (C:\, D:\ ...).
    pub drives: Vec<PathBuf>,
}

impl Roots {
    pub fn detect() -> Option<Roots> {
        let env_path = |k: &str| std::env::var_os(k).map(PathBuf::from);
        let system_root = env_path("SystemRoot").unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let system_drive = std::env::var_os("SystemDrive")
            .map(|d| PathBuf::from(format!("{}\\", d.to_string_lossy().trim_end_matches('\\'))))
            .unwrap_or_else(|| PathBuf::from(r"C:\"));
        let program_data = env_path("ProgramData").unwrap_or_else(|| system_drive.join("ProgramData"));
        let drives = crate::drives::list_drives()
            .into_iter()
            .map(|d| PathBuf::from(format!("{}\\", d.mount)))
            .collect();
        Some(Roots {
            home: dirs::home_dir()?,
            local: dirs::cache_dir()?,
            roaming: dirs::config_dir()?,
            temp: temp_dir(),
            system_root,
            system_drive,
            program_data,
            drives,
        })
    }

    /// Thư mục hệ thống chỉ ghi được khi elevated: dưới %SystemRoot%, %ProgramData%, và các
    /// thư mục nâng cấp Windows ở gốc ổ hệ thống ($WinREAgent, $WINDOWS.~BT, Windows.old…).
    pub fn needs_admin(&self, path: &Path) -> bool {
        let p = lower(path);
        let under = |base: &Path| p.starts_with(&format!("{}\\", lower(base).trim_end_matches('\\')));
        if under(&self.system_root) || under(&self.program_data) {
            return true;
        }
        let drive = lower(&self.system_drive);
        match p.strip_prefix(&drive) {
            Some(rest) => rest.starts_with('$') || rest.starts_with("windows.old") || rest.starts_with("config.msi"),
            None => false,
        }
    }
}

/// Thư mục tạm của người dùng ở dạng đầy đủ, để so được với các đường dẫn khác.
pub fn temp_dir() -> PathBuf {
    crate::disk_entries::long_path(&std::env::temp_dir())
}

pub fn lower(p: &Path) -> String {
    p.to_string_lossy().to_ascii_lowercase()
}

/// Tạo một mục; `paths` rỗng nghĩa là dùng chính `path`. Trả None nếu không đường dẫn nào tồn tại.
/// Mục xoá cả gốc (`keep_root = false`) có thể là một file lẻ (ví dụ `MEMORY.DMP`); mục giữ gốc
/// thì phải là thư mục.
#[allow(clippy::too_many_arguments)]
pub fn make_entry(
    roots: &Roots,
    id: impl Into<String>,
    group: &str,
    label: Text,
    note: Text,
    path: PathBuf,
    paths: Vec<PathBuf>,
    safety: Safety,
    keep_root: bool,
) -> Option<CatalogEntry> {
    let path = native(&path);
    // Cùng một thư mục có thể đến từ hai nguồn với cách viết khác nhau (`d:/Steam`, `D:\Steam`).
    let mut seen: HashSet<String> = HashSet::new();
    let paths: Vec<PathBuf> = if paths.is_empty() { vec![path.clone()] } else { paths }
        .into_iter()
        .map(|p| native(&p))
        .filter(|p| p.is_dir() || (!keep_root && p.is_file()))
        .filter(|p| seen.insert(lower(p)))
        .collect();
    if paths.is_empty() {
        return None;
    }
    let needs_admin = paths.iter().any(|p| roots.needs_admin(p));
    Some(CatalogEntry { id: id.into(), group: group.to_string(), label, note, path, paths, safety, keep_root, needs_admin, excludes: Vec::new(), min_age_hours: 0, shares_links: false, in_use_by: None })
}

/// Trả về các mục có tồn tại trên máy này. Mục tĩnh đi trước để khi trùng đường dẫn với
/// mục sinh động thì giữ nhãn/ghi chú đã viết tay; mục sinh động trùng hoàn toàn bị bỏ.
pub fn existing_entries() -> Vec<CatalogEntry> {
    let Some(r) = Roots::detect() else { return Vec::new() };
    let mut all = crate::catalog_specs::entries(&r);
    all.extend(crate::catalog_dynamic::entries(&r));
    let mut seen: HashSet<String> = HashSet::new();
    all.retain_mut(|e| {
        e.paths.retain(|p| !seen.contains(&lower(p)));
        if e.paths.is_empty() {
            return false;
        }
        seen.extend(e.paths.iter().map(|p| lower(p)));
        true
    });
    refine(&mut all, &crate::settings::load_offline().excluded_roots, &Running::snapshot());
    all
}

/// Mục mà mọi thứ bên trong là đồ tạm của chương trình khác: file còn mới có thể đang được dùng.
fn is_temp_like(e: &CatalogEntry) -> bool {
    matches!(e.id.as_str(), "user-temp" | "windows-temp" | "claude-temp" | "winget-cache" | "choco-temp" | "squirrel-temp") || (e.group == "temp" && e.keep_root)
}

const TEMP_MIN_AGE_HOURS: u32 = 24;
const LINKED_STORES: &[&str] = &["uv-cache", "pnpm-store", "bun-cache", "conda-pkgs", "claude-old-versions"];

/// Bổ sung quy tắc giữ lại cho từng mục, dựa trên các mục còn lại, cài đặt và tiến trình đang chạy.
fn refine(all: &mut Vec<CatalogEntry>, user_excluded: &[PathBuf], running: &Running) {
    all.retain_mut(|e| {
        e.paths.retain(|p| !user_excluded.iter().any(|ex| is_under(p, ex)));
        !e.paths.is_empty()
    });
    let every_path: Vec<PathBuf> = all.iter().flat_map(|e| e.paths.iter().cloned()).collect();
    for e in all.iter_mut() {
        for p in &e.paths {
            let inside = |q: &&PathBuf| is_under(q, p) && !is_under(p, q);
            e.excludes.extend(every_path.iter().filter(inside).chain(user_excluded.iter().filter(inside)).cloned());
        }
        if is_temp_like(e) {
            e.min_age_hours = TEMP_MIN_AGE_HOURS;
            e.excludes.extend(e.paths.iter().flat_map(|p| running.busy_children(p)));
        }
        e.shares_links = LINKED_STORES.contains(&e.id.as_str());
        e.in_use_by = running.owner_of(&e.paths, matches!(e.group.as_str(), "app" | "editor"));
    }
}

/// Gắn lại quy tắc giữ vào yêu cầu dọn. Yêu cầu đến từ giao diện, còn danh mục và danh sách
/// tiến trình có thể đã đổi từ lúc quét, nên không tin riêng những gì giao diện gửi.
pub fn apply_guards(items: &mut [CleanItem]) {
    let entries = existing_entries();
    for it in items {
        for e in entries.iter().filter(|e| e.paths.iter().any(|p| it.paths.iter().any(|q| lower(p) == lower(q)))) {
            it.excludes.extend(e.excludes.iter().cloned());
            it.min_age_hours = it.min_age_hours.max(e.min_age_hours);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots() -> Roots {
        Roots {
            home: PathBuf::from(r"C:\Users\x"),
            local: PathBuf::from(r"C:\Users\x\AppData\Local"),
            roaming: PathBuf::from(r"C:\Users\x\AppData\Roaming"),
            temp: PathBuf::from(r"C:\Users\x\AppData\Local\Temp"),
            system_root: PathBuf::from(r"C:\Windows"),
            system_drive: PathBuf::from(r"C:\"),
            program_data: PathBuf::from(r"C:\ProgramData"),
            drives: vec![PathBuf::from(r"C:\"), PathBuf::from(r"D:\")],
        }
    }

    #[test]
    fn admin_only_for_system_locations() {
        let r = roots();
        for p in [
            r"C:\Windows\Temp",
            r"C:\Windows\SoftwareDistribution\Download",
            r"C:\$WinREAgent",
            r"C:\Windows.old",
            r"C:\Config.Msi",
            r"C:\ProgramData\Package Cache",
        ] {
            assert!(r.needs_admin(Path::new(p)), "{p}");
        }
        for p in [r"C:\Users\x\AppData\Local\Temp", r"D:\Temp", r"D:\$WinREAgent", r"C:\WindowsApps"] {
            assert!(!r.needs_admin(Path::new(p)), "{p}");
        }
    }

    #[test]
    fn one_folder_written_two_ways_is_listed_once() {
        let Some(r) = Roots::detect() else { return };
        let dir = native(&std::env::temp_dir());
        let slashes = PathBuf::from(dir.to_string_lossy().replace('\\', "/").to_uppercase());
        let e = make_entry(&r, "t", "temp", Text::same("t"), Text::same("t"), dir.clone(), vec![dir.clone(), slashes], Safety::Safe, true).unwrap();
        assert_eq!(e.paths, vec![dir]);
    }

    #[test]
    fn catalog_never_contains_duplicate_paths() {
        let entries = existing_entries();
        let mut seen = HashSet::new();
        for e in &entries {
            assert!(!e.paths.is_empty(), "{} has no paths", e.id);
            for p in &e.paths {
                assert!(seen.insert(lower(p)), "duplicate path {p:?} in {}", e.id);
            }
        }
    }

    /// Mục nằm trong mục khác phải bị loại khỏi mục ngoài, nếu không sẽ đếm và dọn hai lần.
    #[test]
    fn nested_entries_are_excluded_from_their_parent() {
        let entries = existing_entries();
        for outer in &entries {
            for inner in entries.iter().flat_map(|e| &e.paths) {
                if outer.paths.iter().any(|p| is_under(inner, p) && !is_under(p, inner)) {
                    assert!(outer.excludes.contains(inner), "{} counts {inner:?} twice", outer.id);
                }
            }
        }
    }

    /// Mục đã hiện trong danh sách thì phải dọn được; hiện dung lượng rồi từ chối là báo sai.
    #[test]
    fn everything_listed_can_be_cleaned() {
        for e in existing_entries() {
            for p in &e.paths {
                assert!(!crate::cleaner::is_protected(p), "{} lists protected {p:?}", e.id);
            }
        }
    }
}
