//! App nào đang mở và đang dùng mục nào của danh mục. Cache của app đang chạy bị khoá một phần
//! và được ghi lại ngay, nên UI cần nói trước "đóng Chrome để dọn hết"; thư mục tạm có app chạy
//! từ bên trong thì phải giữ nguyên cả thư mục đó.

use crate::sizer::path_key;
use std::path::{Path, PathBuf};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Đoạn đường dẫn nhận ra chủ sở hữu, tên file chạy, tên hiển thị.
const OWNERS: &[(&str, &str, &str)] = &[
    (r"\google\chrome\", "chrome.exe", "Chrome"),
    (r"\microsoft\edge\", "msedge.exe", "Edge"),
    (r"\bravesoftware\", "brave.exe", "Brave"),
    (r"\vivaldi\", "vivaldi.exe", "Vivaldi"),
    (r"\coccoc\", "browser.exe", "Cốc Cốc"),
    (r"\opera software\", "opera.exe", "Opera"),
    (r"\arc\user data", "arc.exe", "Arc"),
    (r"\mozilla\firefox\", "firefox.exe", "Firefox"),
    (r"\zen\profiles\", "zen.exe", "Zen Browser"),
    (r"\floorp\", "floorp.exe", "Floorp"),
    (r"\librewolf\", "librewolf.exe", "LibreWolf"),
    (r"\waterfox\", "waterfox.exe", "Waterfox"),
    (r"\steam", "steam.exe", "Steam"),
    (r"\epicgameslauncher\", "epicgameslauncher.exe", "Epic Games"),
    (r"\modrinthapp", "modrinth app.exe", "Modrinth"),
    (r"\spotify\", "spotify.exe", "Spotify"),
    (r"\telegram desktop\", "telegram.exe", "Telegram"),
    (r"\appdata\roaming\code\", "code.exe", "VS Code"),
    (r"\docker\", "docker desktop.exe", "Docker Desktop"),
    (r"\zed\", "zed.exe", "Zed"),
];

/// Đường dẫn file chạy (chữ thường) của mọi tiến trình đọc được.
pub struct Running {
    exes: Vec<String>,
}

impl Running {
    pub fn snapshot() -> Running {
        let mut sys = System::new();
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet));
        let mut exes: Vec<String> = sys.processes().values().filter_map(|p| p.exe().map(path_key)).collect();
        exes.sort();
        exes.dedup();
        Running { exes }
    }

    fn has_exe_named(&self, name: &str) -> bool {
        self.exes.iter().any(|e| e.rsplit('\\').next() == Some(name))
    }

    /// Tên app đang chạy và sở hữu một trong các thư mục, nếu nhận ra. `by_folder_name`: thử
    /// cả tên thư mục cha, đúng với app Electron nhưng không đúng với cache của công cụ dòng lệnh.
    pub fn owner_of(&self, paths: &[PathBuf], by_folder_name: bool) -> Option<String> {
        for p in paths {
            let key = format!("{}\\", path_key(p));
            if let Some((_, _, name)) = OWNERS.iter().find(|(part, exe, _)| key.contains(part) && self.has_exe_named(exe)) {
                return Some((*name).to_string());
            }
            if !by_folder_name {
                continue;
            }
            // App Electron: %APPDATA%\Discord\Cache thuộc về discord.exe.
            for dir in p.ancestors().skip(1).take(2) {
                let Some(stem) = dir.file_name().map(|n| n.to_string_lossy().to_string()) else { continue };
                let generic = ["local", "roaming", "locallow", "temp", "system32", "microsoft", "windows"];
                if !generic.contains(&stem.to_lowercase().as_str()) && self.has_exe_named(&format!("{}.exe", stem.to_lowercase())) {
                    return Some(stem);
                }
            }
        }
        None
    }

    /// Con trực tiếp của `dir` đang có tiến trình chạy từ bên trong.
    pub fn busy_children(&self, dir: &Path) -> Vec<PathBuf> {
        let prefix = format!("{}\\", path_key(dir));
        let mut out: Vec<PathBuf> = self.exes.iter().filter_map(|e| e.strip_prefix(&prefix)).filter_map(|rest| rest.split('\\').next()).map(|c| dir.join(c)).collect();
        out.dedup();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(exes: &[&str]) -> Running {
        Running { exes: exes.iter().map(|e| e.to_lowercase()).collect() }
    }

    #[test]
    fn finds_the_app_that_owns_a_cache() {
        let r = running(&[r"C:\Program Files\Google\Chrome\Application\chrome.exe", r"C:\Users\x\AppData\Local\Discord\app-1\Discord.exe"]);
        let own = |p: &str| r.owner_of(&[PathBuf::from(p)], true);
        assert_eq!(own(r"C:\Users\x\AppData\Local\Google\Chrome\User Data\Default\Cache").as_deref(), Some("Chrome"));
        assert_eq!(own(r"C:\Users\x\AppData\Roaming\discord\Code Cache").as_deref(), Some("discord"));
        assert_eq!(own(r"C:\Users\x\AppData\Local\Microsoft\Edge\User Data\Default\Cache"), None);
        assert_eq!(own(r"C:\Users\x\AppData\Local\npm-cache"), None);
    }

    #[test]
    fn a_program_running_from_temp_keeps_its_folder() {
        let r = running(&[r"C:\T\portable\bin\a.exe", r"C:\T\portable\b.exe", r"C:\Other\c.exe"]);
        assert_eq!(r.busy_children(Path::new(r"C:\T")), vec![PathBuf::from(r"C:\T\portable")]);
    }
}
