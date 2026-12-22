//! Xoá thẳng một hay nhiều cây thư mục, không đi theo symlink/junction.
//!
//! Lượt đầu nhiều thread cùng xoá file, mỗi file chỉ mở một lần để vừa đọc dung lượng vừa xoá.
//! Lượt sau xoá các thư mục đã rỗng, từ trong ra ngoài. Một file kẹt chỉ giữ lại các thư mục
//! chứa nó.

use crate::disk_entries::{delete_file, file_facts, list};
use crate::sizer::path_key;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Quy tắc giữ lại trong lúc xoá, trùng với quy tắc lúc đo (`sizer::Rules`).
#[derive(Default)]
pub struct Guard {
    pub excludes: HashSet<String>,
    pub cutoff: Option<u64>,
}

impl Guard {
    pub fn is_empty(&self) -> bool {
        self.excludes.is_empty() && self.cutoff.is_none()
    }

    pub fn excluded(&self, path: &Path) -> bool {
        !self.excludes.is_empty() && self.excludes.contains(&path_key(path))
    }

    fn after_cutoff(&self, touched: u64) -> bool {
        self.cutoff.is_some_and(|c| touched > c)
    }

    pub fn too_recent(&self, meta: &fs::Metadata) -> bool {
        let secs = |t: std::io::Result<SystemTime>| t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        self.after_cutoff(secs(meta.created()).max(secs(meta.modified())))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Tally {
    pub freed: u64,
    pub removed: u64,
    pub skipped: u64,
    pub kept: u64,
}

impl Tally {
    fn add(&mut self, o: Tally) {
        self.freed += o.freed;
        self.removed += o.removed;
        self.skipped += o.skipped;
        self.kept += o.kept;
    }
}

struct Dir {
    path: PathBuf,
    depth: usize,
    /// Vừa được tạo hoặc sửa trước khi ta xoá gì bên trong: app có thể sắp ghi vào.
    recent: bool,
}

#[derive(Default)]
struct State {
    tally: Tally,
    dirs: Vec<Dir>,
    /// Thư mục còn chứa thứ không xoá được hoặc cố ý giữ.
    blocked: HashSet<PathBuf>,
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

/// Xoá một file; trả số byte ổ đĩa lấy lại được, None khi không xoá được.
fn remove_file(path: &Path) -> Option<u64> {
    if let Some(facts) = delete_file(path) {
        return Some(facts.freed());
    }
    // Hệ thống file không hỗ trợ cách xoá trên (FAT, exFAT, ổ mạng): xoá kiểu thường.
    let freed = file_facts(path).map_or(0, |f| f.freed());
    if fs::remove_file(path).is_err() {
        clear_readonly(path);
        fs::remove_file(path).ok()?;
    }
    Some(freed)
}

/// Chỉ bỏ liên kết, không đụng đích. Junction thư mục cần `remove_dir`.
fn remove_link(path: &Path) -> bool {
    fs::remove_dir(path).is_ok() || fs::remove_file(path).is_ok()
}

fn remove_empty_dir(path: &Path) -> bool {
    fs::remove_dir(path).is_ok() || {
        clear_readonly(path);
        fs::remove_dir(path).is_ok()
    }
}

pub fn remove_trees(roots: &[PathBuf], guard: &Guard) -> Tally {
    let mut start = State::default();
    let mut seeds = Vec::new();
    for root in roots {
        let Ok(meta) = fs::symlink_metadata(root) else {
            start.tally.skipped += 1;
            continue;
        };
        if guard.excluded(root) {
            start.tally.kept += 1;
        } else if meta.is_dir() && !meta.file_type().is_symlink() {
            seeds.push(Dir { path: root.clone(), depth: 0, recent: guard.too_recent(&meta) });
        } else {
            start.tally.add(remove_leaf(root, meta.file_type().is_symlink(), guard.too_recent(&meta)));
        }
    }
    let state = Mutex::new(start);
    let visit = |dir: Dir, more: &mut Vec<Dir>| {
        let mut here = Tally::default();
        match list(&dir.path) {
            Err(_) => here.skipped += 1,
            Ok(entries) => {
                for e in entries {
                    let path = dir.path.join(&e.name);
                    if guard.excluded(&path) {
                        here.kept += 1;
                    } else if e.is_dir && !e.is_link {
                        more.push(Dir { path, depth: dir.depth + 1, recent: guard.after_cutoff(e.touched()) });
                    } else {
                        here.add(remove_leaf(&path, e.is_link, guard.after_cutoff(e.touched())));
                    }
                }
            }
        }
        let mut s = state.lock().unwrap();
        s.tally.add(here);
        if here.skipped + here.kept > 0 {
            s.blocked.insert(dir.path.clone());
        }
        s.dirs.push(dir);
    };
    crate::tree_walk::run(seeds, visit, || {});

    let State { mut tally, mut dirs, mut blocked } = state.into_inner().unwrap();
    dirs.sort_by(|a, b| b.depth.cmp(&a.depth));
    for level in dirs.chunk_by(|a, b| a.depth == b.depth) {
        let failed = Mutex::new((Tally::default(), Vec::new()));
        crate::tree_walk::run(level.iter().collect(), |d: &Dir, _| {
            let mut one = Tally::default();
            if !blocked.contains(&d.path) {
                match () {
                    _ if d.recent => one.kept = 1,
                    _ if remove_empty_dir(&d.path) => one.removed = 1,
                    _ => one.skipped = 1,
                }
            }
            let mut f = failed.lock().unwrap();
            f.0.add(one);
            if one.removed == 0 {
                f.1.extend(d.path.parent().map(Path::to_path_buf));
            }
        }, || {});
        let (t, parents) = failed.into_inner().unwrap();
        tally.add(t);
        blocked.extend(parents);
    }
    tally
}

/// File hoặc liên kết, không phải thư mục thật.
fn remove_leaf(path: &Path, is_link: bool, recent: bool) -> Tally {
    if recent {
        return Tally { kept: 1, ..Tally::default() };
    }
    let freed = if is_link { remove_link(path).then_some(0) } else { remove_file(path) };
    match freed {
        Some(freed) => Tally { freed, removed: 1, ..Tally::default() },
        None => Tally { skipped: 1, ..Tally::default() },
    }
}
