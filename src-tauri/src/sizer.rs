//! Đo một thư mục theo đúng số byte ổ đĩa sẽ lấy lại nếu dọn nó:
//! - cộng dung lượng cấp phát thật, không cộng độ dài file (xem `disk_entries`);
//! - file có nhiều hardlink chỉ tính một lần, và không tính khi còn tên khác nằm ngoài thư mục
//!   (xoá cache của uv/pnpm không lấy lại được phần đang dùng chung với các dự án);
//! - bỏ qua thư mục con đã có mục riêng và file còn mới, giống hệt lúc dọn.
//!
//! Không đi theo symlink/junction. Các thư mục con được đo bằng nhiều thread (`tree_walk`).

use crate::disk_entries::{file_facts, list};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Default)]
pub struct DirStats {
    /// Byte lấy lại được khi xoá.
    pub bytes: u64,
    pub files: u64,
    /// Số thư mục/mục không đọc được (quyền truy cập), để UI báo "một phần".
    pub denied: u64,
    /// Byte của file còn hardlink ở nơi khác: xoá ở đây không làm ổ trống thêm.
    pub shared: u64,
    /// Byte của file còn mới, sẽ được giữ lại khi dọn.
    pub recent: u64,
    /// Lần ghi mới nhất trong cây (giây epoch).
    pub newest: u64,
}

impl DirStats {
    pub fn add(&mut self, o: &DirStats) {
        self.bytes += o.bytes;
        self.files += o.files;
        self.denied += o.denied;
        self.shared += o.shared;
        self.recent += o.recent;
        self.newest = self.newest.max(o.newest);
    }
}

/// Những gì phép đo phải bỏ qua. Bộ dọn dùng cùng quy tắc nên số báo trước khớp số lấy lại.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rules<'a> {
    pub excludes: &'a [PathBuf],
    /// Giữ file tạo/sửa trong ngần này giờ; 0 là không giữ.
    pub min_age_hours: u32,
    /// Mở từng file để đếm hardlink ra ngoài thư mục. Tốn thêm thời gian nên chỉ bật cho kho gói.
    pub check_links: bool,
}

/// Mốc thời gian: file chạm sau mốc này là "còn mới".
pub fn cutoff(min_age_hours: u32) -> Option<u64> {
    if min_age_hours == 0 {
        return None;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    Some(now.saturating_sub(min_age_hours as u64 * 3600))
}

/// Dạng so sánh của đường dẫn: chữ thường, phân cách `\`, không có `\` cuối.
pub fn path_key(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase().trim_end_matches('\\').to_string()
}

/// Số file giữa hai lần báo tiến trình.
const PROGRESS_EVERY: u64 = 4096;

pub fn dir_stats(root: &Path, cancel: &AtomicBool) -> DirStats {
    measure(root, &Rules::default(), cancel, |_| {})
}

/// Như `dir_stats` nhưng gọi `on_progress` định kỳ với số liệu tạm để UI hiện số đang tăng.
pub fn dir_stats_with(root: &Path, cancel: &AtomicBool, on_progress: impl FnMut(&DirStats)) -> DirStats {
    measure(root, &Rules::default(), cancel, on_progress)
}

/// Hardlink của một file mới thấy được một phần trong thư mục đang đo.
struct Linked {
    allocated: u64,
    links: u32,
    seen: u32,
}

/// Phần các thread cùng cộng vào trong lúc đo.
#[derive(Default)]
struct Walked {
    stats: DirStats,
    seen_ids: HashSet<u64>,
    linked: HashMap<u64, Linked>,
}

pub fn measure(root: &Path, rules: &Rules, cancel: &AtomicBool, mut on_progress: impl FnMut(&DirStats)) -> DirStats {
    let mut stats = DirStats::default();
    if cancel.load(Ordering::Relaxed) {
        return stats;
    }
    // Mục danh mục có thể là một file lẻ (MEMORY.DMP): đo chính nó. Symlink thì bỏ như bên dưới.
    if let Ok(m) = std::fs::symlink_metadata(root) {
        if m.file_type().is_symlink() {
            return stats;
        }
        if m.is_file() {
            let facts = file_facts(root);
            let allocated = facts.map(|f| f.allocated).unwrap_or(m.len());
            stats.files = 1;
            if facts.is_some_and(|f| f.links > 1) {
                stats.shared = allocated;
            } else {
                stats.bytes = allocated;
            }
            return stats;
        }
    }
    let excludes: HashSet<String> = rules.excludes.iter().map(|p| path_key(p)).collect();
    let cutoff = cutoff(rules.min_age_hours);
    let state = Mutex::new(Walked::default());
    let visit = |dir: PathBuf, more: &mut Vec<PathBuf>| {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(entries) = list(&dir) else {
            state.lock().unwrap().stats.denied += 1;
            return;
        };
        let mut here = DirStats::default();
        let mut files: Vec<(u64, u64, u32)> = Vec::new();
        for e in entries {
            if e.is_link {
                continue;
            }
            if !excludes.is_empty() && excludes.contains(&path_key(&dir.join(&e.name))) {
                continue;
            }
            if e.is_dir {
                more.push(dir.join(&e.name));
                continue;
            }
            here.newest = here.newest.max(e.modified);
            if cutoff.is_some_and(|c| e.touched() > c) {
                here.recent += e.allocated;
                continue;
            }
            here.files += 1;
            if e.allocated == 0 {
                continue;
            }
            let links = if rules.check_links { file_facts(&dir.join(&e.name)).map_or(1, |f| f.links) } else { 1 };
            if e.file_id == 0 {
                here.bytes += e.allocated;
            } else {
                files.push((e.file_id, e.allocated, links));
            }
        }
        // Khoá một lần cho cả thư mục.
        let mut w = state.lock().unwrap();
        for (id, allocated, links) in files {
            if links > 1 {
                w.linked.entry(id).or_insert(Linked { allocated, links, seen: 0 }).seen += 1;
            } else if w.seen_ids.insert(id) {
                here.bytes += allocated;
            }
        }
        w.stats.add(&here);
    };
    let mut reported = 0u64;
    crate::tree_walk::run(vec![root.to_path_buf()], visit, || {
        let now = state.lock().unwrap().stats;
        if now.files >= reported + PROGRESS_EVERY {
            reported = now.files;
            on_progress(&now);
        }
    });
    let Walked { mut stats, linked, .. } = state.into_inner().unwrap();
    for l in linked.values() {
        if l.seen >= l.links {
            stats.bytes += l.allocated;
        } else {
            stats.shared += l.allocated;
        }
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const FILE: usize = 8192;

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("slclean-sizer-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn fixture(name: &str, dirs: usize) -> PathBuf {
        let root = scratch(name);
        for i in 0..dirs {
            let d = root.join(format!("d{i}/e/f"));
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("x.bin"), vec![1u8; FILE]).unwrap();
        }
        root
    }

    fn off() -> AtomicBool {
        AtomicBool::new(false)
    }

    #[test]
    fn counts_bytes_and_files_of_nested_tree() {
        let root = fixture("basic", 40);
        let st = dir_stats(&root, &off());
        assert_eq!(st.bytes, 40 * FILE as u64, "{st:?}");
        assert_eq!(st.files, 40, "{st:?}");
        assert_eq!(st.denied, 0, "{st:?}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_dir_is_denied_not_panic() {
        let st = dir_stats(Path::new(r"C:\definitely\not\here-slclean"), &off());
        assert_eq!(st.bytes, 0);
        assert_eq!(st.denied, 1);
    }

    #[test]
    fn hard_links_inside_the_folder_count_once() {
        let root = scratch("links-in");
        fs::write(root.join("a"), vec![1u8; FILE]).unwrap();
        fs::hard_link(root.join("a"), root.join("b")).unwrap();
        for check_links in [false, true] {
            let st = measure(&root, &Rules { check_links, ..Rules::default() }, &off(), |_| {});
            assert_eq!((st.bytes, st.shared, st.files), (FILE as u64, 0, 2), "{st:?}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn hard_links_kept_alive_elsewhere_are_not_reclaimable() {
        let root = scratch("links-out");
        fs::create_dir_all(root.join("store")).unwrap();
        fs::create_dir_all(root.join("project")).unwrap();
        fs::write(root.join("store/pkg"), vec![1u8; FILE]).unwrap();
        fs::write(root.join("store/unused"), vec![1u8; 2 * FILE]).unwrap();
        fs::hard_link(root.join("store/pkg"), root.join("project/pkg")).unwrap();
        let st = measure(&root.join("store"), &Rules { check_links: true, ..Rules::default() }, &off(), |_| {});
        assert_eq!((st.bytes, st.shared), (2 * FILE as u64, FILE as u64), "{st:?}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn excluded_folders_and_recent_files_are_left_out() {
        let root = scratch("rules");
        fs::create_dir_all(root.join("Other")).unwrap();
        fs::write(root.join("Other/x"), vec![1u8; FILE]).unwrap();
        fs::write(root.join("mine"), vec![1u8; FILE]).unwrap();
        let excludes = [root.join("other")];
        let st = measure(&root, &Rules { excludes: &excludes, ..Rules::default() }, &off(), |_| {});
        assert_eq!((st.bytes, st.files), (FILE as u64, 1), "{st:?}");
        let st = measure(&root, &Rules { excludes: &excludes, min_age_hours: 24, ..Rules::default() }, &off(), |_| {});
        assert_eq!((st.bytes, st.recent), (0, FILE as u64), "{st:?}");
        let _ = fs::remove_dir_all(&root);
    }

    /// 60 lần đo cùng lúc trên pool riêng phải cho cùng kết quả (không có "threadpool busy").
    #[test]
    fn many_concurrent_walks_never_starve() {
        let root = fixture("starve", 40);
        let cancel = off();
        let results = crate::parallel::map((0..60).collect::<Vec<_>>(), 60, |_| dir_stats(&root, &cancel));
        for st in &results {
            assert_eq!(st.bytes, 40 * FILE as u64, "{st:?}");
            assert_eq!(st.denied, 0, "{st:?}");
        }
        let _ = fs::remove_dir_all(&root);
    }
}
