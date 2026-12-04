//! Reversible Windows 10/11 shell, privacy, and performance tweaks inspired by
//! Windhawk, Winhance, and Chris Titus WinUtil, plus safe maintenance actions.

use crate::catalog::Text;
use serde::Serialize;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, Serialize)]
pub struct SystemTweak {
    pub id: String,
    /// "shell" | "privacy" | "performance"
    pub category: String,
    pub title: Text,
    pub note: Text,
    pub needs_admin: bool,
    pub recommended: bool,
    pub enabled: bool,
}

struct TweakMeta {
    id: &'static str,
    category: &'static str,
    title: (&'static str, &'static str),
    note: (&'static str, &'static str),
    needs_admin: bool,
    recommended: bool,
}

const TWEAKS: &[TweakMeta] = &[
    TweakMeta {
        id: "win11_classic_context_menu",
        category: "shell",
        title: ("Menu chuột phải đầy đủ trên Windows 11", "Classic full right-click menu on Windows 11"),
        note: (
            "Hiện trực tiếp toàn bộ mục chuột phải thay vì ẩn sau 'Show more options'. Cần khởi động lại Explorer để áp dụng ngay.",
            "Show the full context menu directly instead of hiding items behind 'Show more options'. Restart Explorer to apply immediately.",
        ),
        needs_admin: false,
        recommended: true,
    },
    TweakMeta {
        id: "taskbar_end_task",
        category: "shell",
        title: ("Thêm nút 'End Task' vào menu chuột phải Taskbar", "Add 'End Task' to Taskbar right-click menu"),
        note: (
            "Đóng nhanh phần mềm bị treo ngay từ thanh Taskbar Windows 11 mà không cần mở Task Manager.",
            "Force-close hung apps directly from the Windows 11 Taskbar without opening Task Manager.",
        ),
        needs_admin: false,
        recommended: true,
    },
    TweakMeta {
        id: "explorer_show_extensions",
        category: "shell",
        title: ("Luôn hiện đuôi mở rộng file trong Explorer", "Always show file extensions in Explorer"),
        note: (
            "Hiển thị rõ .exe, .pdf, .zip để tránh nhầm file giả mạo và thao tác nhanh hơn.",
            "Display .exe, .pdf, and .zip extensions clearly to prevent spoofed files and speed up work.",
        ),
        needs_admin: false,
        recommended: true,
    },
    TweakMeta {
        id: "explorer_compact_view",
        category: "shell",
        title: ("Chế độ hiển thị gọn (Compact Mode) trong File Explorer", "Compact spacing in Windows 11 File Explorer"),
        note: (
            "Giảm khoảng trắng thừa giữa các dòng file trong Windows 11 Explorer để xem được nhiều mục hơn.",
            "Reduce vertical padding between rows in Windows 11 File Explorer to view more items at once.",
        ),
        needs_admin: false,
        recommended: false,
    },
    TweakMeta {
        id: "disable_bing_start_search",
        category: "privacy",
        title: ("Tắt tìm kiếm Bing Web trong Start Menu", "Disable Bing web results in Start Menu"),
        note: (
            "Start Menu chỉ tìm file và ứng dụng trên máy, mở nhanh hơn và không tải quảng cáo web.",
            "Keep Start Menu search strictly local to your PC for faster results without web clutter.",
        ),
        needs_admin: false,
        recommended: true,
    },
    TweakMeta {
        id: "disable_windows_tips_ads",
        category: "privacy",
        title: ("Tắt gợi ý quảng cáo, mẹo vặt và app đề xuất", "Disable Windows tips, lock screen ads, and app promotions"),
        note: (
            "Tắt gợi ý cài app và thông báo quảng cáo trong Start Menu, Settings và màn hình khóa.",
            "Turn off promoted app suggestions and marketing tips across Start, Settings, and Lock Screen.",
        ),
        needs_admin: false,
        recommended: true,
    },
    TweakMeta {
        id: "disable_advertising_id",
        category: "privacy",
        title: ("Tắt mã theo dõi quảng cáo Windows (Advertising ID)", "Disable Windows Advertising ID tracking"),
        note: (
            "Ngăn các ứng dụng dùng mã định danh chung của Windows để theo dõi hành vi quảng cáo.",
            "Prevent apps from using the system Advertising ID for cross-app ad profiling.",
        ),
        needs_admin: false,
        recommended: true,
    },
    TweakMeta {
        id: "disable_copilot_sidebar",
        category: "privacy",
        title: ("Tắt nút và thanh bên Windows Copilot", "Disable Windows Copilot sidebar"),
        note: (
            "Ẩn và vô hiệu hóa tiến trình thanh bên Copilot nếu bạn không sử dụng để tiết kiệm RAM.",
            "Hide and disable the built-in Copilot sidebar to keep the desktop clean and save memory.",
        ),
        needs_admin: false,
        recommended: false,
    },
    TweakMeta {
        id: "disable_game_dvr",
        category: "performance",
        title: ("Tắt quay nền Xbox GameDVR", "Disable Xbox GameDVR background capture"),
        note: (
            "Giảm độ trễ và tránh tụt khung hình (FPS drop) khi chơi game toàn màn hình hoặc làm đồ họa.",
            "Reduce input latency and prevent frame drops caused by background GameDVR capture.",
        ),
        needs_admin: false,
        recommended: true,
    },
    TweakMeta {
        id: "raw_mouse_input",
        category: "performance",
        title: ("Tắt gia tốc chuột (Enhance Pointer Precision)", "Disable mouse acceleration (raw 1:1 pointer)"),
        note: (
            "Giữ tốc độ di chuột chính xác 1:1 cho thao tác thiết kế, lập trình và chơi game bắn súng.",
            "Keep pointer movement linear 1:1 for precision desktop work and competitive games.",
        ),
        needs_admin: false,
        recommended: false,
    },
];

pub fn tweak_ids() -> Vec<&'static str> {
    TWEAKS.iter().map(|t| t.id).collect()
}

#[cfg(windows)]
mod win_tweaks {
    use crate::registry::{self, HKEY_CURRENT_USER};

    const CLSID_WIN11_MENU: &str = r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}";
    const CLSID_WIN11_MENU_INPROC: &str = r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32";
    const EXPLORER_ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    const TASKBAR_DEV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings";
    const EXPLORER_POLICIES: &str = r"Software\Policies\Microsoft\Windows\Explorer";
    const CONTENT_DELIVERY: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
    const ADVERTISING_INFO: &str = r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo";
    const COPILOT_POLICY: &str = r"Software\Policies\Microsoft\Windows\WindowsCopilot";
    const GAME_CONFIG: &str = r"System\GameConfigStore";
    const GAME_DVR: &str = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";
    const MOUSE_KEY: &str = r"Control Panel\Mouse";

    pub fn is_enabled(id: &str) -> bool {
        match id {
            "win11_classic_context_menu" => registry::open(HKEY_CURRENT_USER, CLSID_WIN11_MENU_INPROC).is_some(),
            "taskbar_end_task" => registry::open(HKEY_CURRENT_USER, TASKBAR_DEV).and_then(|k| k.dword("TaskbarEndTask")) == Some(1),
            "explorer_show_extensions" => registry::open(HKEY_CURRENT_USER, EXPLORER_ADV).and_then(|k| k.dword("HideFileExt")) == Some(0),
            "explorer_compact_view" => registry::open(HKEY_CURRENT_USER, EXPLORER_ADV).and_then(|k| k.dword("UseCompactMode")) == Some(1),
            "disable_bing_start_search" => registry::open(HKEY_CURRENT_USER, EXPLORER_POLICIES).and_then(|k| k.dword("DisableSearchBoxSuggestions")) == Some(1),
            "disable_windows_tips_ads" => {
                if let Some(k) = registry::open(HKEY_CURRENT_USER, CONTENT_DELIVERY) {
                    k.dword("SoftLandingEnabled") == Some(0) && k.dword("SubscribedContent-338389Enabled") == Some(0)
                } else {
                    false
                }
            }
            "disable_advertising_id" => registry::open(HKEY_CURRENT_USER, ADVERTISING_INFO).and_then(|k| k.dword("Enabled")) == Some(0),
            "disable_copilot_sidebar" => registry::open(HKEY_CURRENT_USER, COPILOT_POLICY).and_then(|k| k.dword("TurnOffWindowsCopilot")) == Some(1),
            "disable_game_dvr" => {
                let g1 = registry::open(HKEY_CURRENT_USER, GAME_CONFIG).and_then(|k| k.dword("GameDVR_Enabled")) == Some(0);
                let g2 = registry::open(HKEY_CURRENT_USER, GAME_DVR).and_then(|k| k.dword("AppCaptureEnabled")) == Some(0);
                g1 && g2
            }
            "raw_mouse_input" => registry::open(HKEY_CURRENT_USER, MOUSE_KEY).and_then(|k| k.string("MouseSpeed")).as_deref() == Some("0"),
            _ => false,
        }
    }

    pub fn apply(id: &str, enabled: bool) -> Result<(), String> {
        let map_err = |code: i32| if code == 5 { "needs-admin".to_string() } else { format!("registry-error:{code}") };
        match id {
            "win11_classic_context_menu" => {
                if enabled {
                    let k = registry::create_writable(HKEY_CURRENT_USER, CLSID_WIN11_MENU_INPROC).map_err(map_err)?;
                    k.set_string("", "").map_err(map_err)?;
                } else {
                    match registry::delete_tree(HKEY_CURRENT_USER, CLSID_WIN11_MENU) {
                        Ok(()) | Err(2) => {}
                        Err(code) => return Err(map_err(code)),
                    }
                }
            }
            "taskbar_end_task" => {
                let k = registry::create_writable(HKEY_CURRENT_USER, TASKBAR_DEV).map_err(map_err)?;
                k.set_dword("TaskbarEndTask", if enabled { 1 } else { 0 }).map_err(map_err)?;
            }
            "explorer_show_extensions" => {
                let k = registry::create_writable(HKEY_CURRENT_USER, EXPLORER_ADV).map_err(map_err)?;
                k.set_dword("HideFileExt", if enabled { 0 } else { 1 }).map_err(map_err)?;
            }
            "explorer_compact_view" => {
                let k = registry::create_writable(HKEY_CURRENT_USER, EXPLORER_ADV).map_err(map_err)?;
                k.set_dword("UseCompactMode", if enabled { 1 } else { 0 }).map_err(map_err)?;
            }
            "disable_bing_start_search" => {
                let k = registry::create_writable(HKEY_CURRENT_USER, EXPLORER_POLICIES).map_err(map_err)?;
                if enabled {
                    k.set_dword("DisableSearchBoxSuggestions", 1).map_err(map_err)?;
                } else {
                    k.delete_value("DisableSearchBoxSuggestions").map_err(map_err)?;
                }
            }
            "disable_windows_tips_ads" => {
                let k = registry::create_writable(HKEY_CURRENT_USER, CONTENT_DELIVERY).map_err(map_err)?;
                let v = if enabled { 0 } else { 1 };
                k.set_dword("SubscribedContent-338389Enabled", v).map_err(map_err)?;
                k.set_dword("SoftLandingEnabled", v).map_err(map_err)?;
                k.set_dword("SystemPaneSuggestionsEnabled", v).map_err(map_err)?;
            }
            "disable_advertising_id" => {
                let k = registry::create_writable(HKEY_CURRENT_USER, ADVERTISING_INFO).map_err(map_err)?;
                k.set_dword("Enabled", if enabled { 0 } else { 1 }).map_err(map_err)?;
            }
            "disable_copilot_sidebar" => {
                let k = registry::create_writable(HKEY_CURRENT_USER, COPILOT_POLICY).map_err(map_err)?;
                if enabled {
                    k.set_dword("TurnOffWindowsCopilot", 1).map_err(map_err)?;
                } else {
                    k.delete_value("TurnOffWindowsCopilot").map_err(map_err)?;
                }
            }
            "disable_game_dvr" => {
                let k1 = registry::create_writable(HKEY_CURRENT_USER, GAME_CONFIG).map_err(map_err)?;
                k1.set_dword("GameDVR_Enabled", if enabled { 0 } else { 1 }).map_err(map_err)?;
                let k2 = registry::create_writable(HKEY_CURRENT_USER, GAME_DVR).map_err(map_err)?;
                k2.set_dword("AppCaptureEnabled", if enabled { 0 } else { 1 }).map_err(map_err)?;
            }
            "raw_mouse_input" => {
                let k = registry::create_writable(HKEY_CURRENT_USER, MOUSE_KEY).map_err(map_err)?;
                if enabled {
                    k.set_string("MouseSpeed", "0").map_err(map_err)?;
                    k.set_string("MouseThreshold1", "0").map_err(map_err)?;
                    k.set_string("MouseThreshold2", "0").map_err(map_err)?;
                } else {
                    k.set_string("MouseSpeed", "1").map_err(map_err)?;
                    k.set_string("MouseThreshold1", "6").map_err(map_err)?;
                    k.set_string("MouseThreshold2", "10").map_err(map_err)?;
                }
            }
            _ => return Err("unknown-tweak".into()),
        }
        Ok(())
    }
}

pub fn list_tweaks() -> Vec<SystemTweak> {
    TWEAKS
        .iter()
        .map(|m| {
            #[cfg(windows)]
            let enabled = win_tweaks::is_enabled(m.id);
            #[cfg(not(windows))]
            let enabled = false;

            SystemTweak {
                id: m.id.to_string(),
                category: m.category.to_string(),
                title: Text::new(m.title.0, m.title.1),
                note: Text::new(m.note.0, m.note.1),
                needs_admin: m.needs_admin,
                recommended: m.recommended,
                enabled,
            }
        })
        .collect()
}

pub fn set_tweak(id: &str, enabled: bool) -> Result<SystemTweak, String> {
    let Some(meta) = TWEAKS.iter().find(|t| t.id == id) else {
        return Err("unknown-tweak".into());
    };
    #[cfg(windows)]
    {
        win_tweaks::apply(id, enabled)?;
    }
    #[cfg(not(windows))]
    let _ = enabled;

    Ok(SystemTweak {
        id: meta.id.to_string(),
        category: meta.category.to_string(),
        title: Text::new(meta.title.0, meta.title.1),
        note: Text::new(meta.note.0, meta.note.1),
        needs_admin: meta.needs_admin,
        recommended: meta.recommended,
        enabled,
    })
}

pub fn run_maintenance_action(action: &str) -> Result<String, String> {
    match action {
        "flush_dns" => {
            #[cfg(windows)]
            {
                let out = std::process::Command::new("ipconfig")
                    .arg("/flushdns")
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
                    .map_err(|e| format!("flush-dns-failed: {e}"))?;
                if out.status.success() {
                    Ok("dns-flushed".into())
                } else {
                    Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
                }
            }
            #[cfg(not(windows))]
            Ok("dns-flushed".into())
        }
        "restart_explorer" => {
            #[cfg(windows)]
            {
                let _ = std::process::Command::new("taskkill")
                    .args(["/F", "/IM", "explorer.exe"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .status();
                std::thread::sleep(std::time::Duration::from_millis(350));
                std::process::Command::new("explorer.exe")
                    .spawn()
                    .map_err(|e| format!("explorer-restart-failed: {e}"))?;
                Ok("explorer-restarted".into())
            }
            #[cfg(not(windows))]
            Ok("explorer-restarted".into())
        }
        "high_perf_power" => {
            #[cfg(windows)]
            {
                let out = std::process::Command::new("powercfg")
                    .args(["/setactive", "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
                    .map_err(|e| format!("powercfg-failed: {e}"))?;
                if out.status.success() {
                    Ok("power-plan-updated".into())
                } else {
                    // Fallback: duplicate Ultimate Performance scheme if High Performance is hidden.
                    let _ = std::process::Command::new("powercfg")
                        .args(["-duplicatescheme", "e9a42b02-d5df-448d-aa00-03f14749eb61"])
                        .creation_flags(CREATE_NO_WINDOW)
                        .output();
                    Ok("power-plan-duplicated".into())
                }
            }
            #[cfg(not(windows))]
            Ok("power-plan-updated".into())
        }
        _ => Err("unknown-action".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn tweak_ids_are_unique_and_valid_categories() {
        let mut seen = HashSet::new();
        for t in list_tweaks() {
            assert!(seen.insert(t.id.clone()), "duplicate tweak id: {}", t.id);
            assert!(matches!(t.category.as_str(), "shell" | "privacy" | "performance"));
            assert!(!t.title.vi.is_empty() && !t.title.en.is_empty());
            assert!(!t.note.vi.is_empty() && !t.note.en.is_empty());
        }
        assert_eq!(seen.len(), 10);
    }

    #[test]
    fn rejects_unknown_tweak_and_action() {
        assert_eq!(set_tweak("nonexistent_tweak", true).unwrap_err(), "unknown-tweak");
        assert_eq!(run_maintenance_action("bad_action").unwrap_err(), "unknown-action");
    }
}
