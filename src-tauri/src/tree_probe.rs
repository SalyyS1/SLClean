//! Soi nhanh vài cấp đầu của một thư mục để lấy tín hiệu "còn được dùng không": có file `.exe`
//! không (app portable), và lần ghi mới nhất bên trong. Thời gian sửa của riêng thư mục gốc chỉ
//! đổi khi con trực tiếp được thêm/xoá, nên một app vừa ghi `User\settings.json` hay một dự án
//! vừa sửa `src\main.rs` vẫn trông như "bỏ trống" nếu chỉ nhìn gốc. Có trần số mục để thư mục
//! khổng lồ không làm chậm quét; chạm trần hay gặp thư mục không đọc được thì báo `incomplete`
//! để nơi gọi không gắn nhãn "xoá an toàn".

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Số cấp được soi, tính cả cấp con trực tiếp (cấp 1).
pub const PROBE_DEPTH: usize = 3;
/// Trần số mục đọc cho mỗi thư mục được soi.
pub const PROBE_BUDGET: usize = 4000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    /// Có file .exe ở bất kỳ cấp nào đã soi.
    pub has_exe: bool,
    /// Có file hay thư mục trông như màn chơi đã lưu.
    pub has_saves: bool,
    /// Lần ghi mới nhất (giây epoch) của chính thư mục và mọi mục đã đọc bên trong.
    pub newest: u64,
    /// Chạm trần `PROBE_BUDGET` hoặc có thư mục không đọc được: kết quả chưa trọn.
    pub incomplete: bool,
}

fn epoch(t: std::io::Result<SystemTime>) -> u64 {
    t.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

/// `Saves`, `SaveGames`, `autosave_1.dat`, `slot1.sav`, `wgs` (kho save của game Xbox).
fn looks_like_save(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("save") || n.ends_with(".sav") || n == "wgs"
}

/// Soi `dir` theo chiều rộng tới `PROBE_DEPTH` cấp, không đi theo junction/symlink.
pub fn probe(dir: &Path) -> Probe {
    let mut out = Probe { newest: std::fs::metadata(dir).map(|m| epoch(m.modified())).unwrap_or(0), ..Probe::default() };
    let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::from([(dir.to_path_buf(), 0)]);
    let mut seen = 0usize;
    while let Some((cur, depth)) = queue.pop_front() {
        let Ok(read) = std::fs::read_dir(&cur) else {
            out.incomplete = true;
            continue;
        };
        for entry in read.flatten() {
            seen += 1;
            if seen > PROBE_BUDGET {
                out.incomplete = true;
                return out;
            }
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            out.has_saves |= looks_like_save(&entry.file_name().to_string_lossy());
            if let Ok(m) = entry.metadata() {
                out.newest = out.newest.max(epoch(m.modified()));
            }
            if ft.is_dir() {
                if depth + 1 < PROBE_DEPTH {
                    queue.push_back((entry.path(), depth + 1));
                }
            } else if entry.path().extension().map(|x| x.eq_ignore_ascii_case("exe")).unwrap_or(false) {
                out.has_exe = true;
            }
        }
    }
    out
}

/// Số ngày từ lần ghi `newest` tới `now`; 0 khi không biết hoặc ở tương lai.
pub fn idle_days(newest: u64, now: u64) -> u64 {
    if newest == 0 || newest >= now {
        0
    } else {
        (now - newest) / 86_400
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("slclean-probe-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn finds_exe_below_the_top_level() {
        let d = scratch("deep-exe");
        std::fs::create_dir_all(d.join("app-1.2.3/bin")).unwrap();
        std::fs::write(d.join("app-1.2.3/bin/Tool.EXE"), b"MZ").unwrap();
        assert!(probe(&d).has_exe, "portable exe two levels down must be seen");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn stops_at_depth_limit() {
        let d = scratch("too-deep");
        let deep = d.join("a/b/c");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("x.exe"), b"MZ").unwrap();
        let p = probe(&d);
        assert!(!p.has_exe, "{p:?}");
        assert!(!p.incomplete, "{p:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn reports_newest_write_inside_the_tree() {
        let d = scratch("newest");
        std::fs::create_dir_all(d.join("User")).unwrap();
        let f = d.join("User/settings.json");
        std::fs::write(&f, b"{}").unwrap();
        let future = UNIX_EPOCH + std::time::Duration::from_secs(4_000_000_000);
        std::fs::File::options().write(true).open(&f).unwrap().set_modified(future).unwrap();
        assert!(probe(&d).newest >= 4_000_000_000);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn missing_folder_is_incomplete() {
        let p = probe(&std::env::temp_dir().join("slclean-probe-does-not-exist-7731"));
        assert!(p.incomplete);
    }

    #[test]
    fn idle_days_handles_unknown_and_future() {
        assert_eq!(idle_days(0, 1_000_000), 0);
        assert_eq!(idle_days(2_000_000, 1_000_000), 0);
        assert_eq!(idle_days(1_000_000 - 3 * 86_400, 1_000_000), 3);
    }
}
