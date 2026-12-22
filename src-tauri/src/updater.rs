//! Lightweight GitHub Releases auto-updater for SLClean.
//! Zero extra crate dependencies: uses TLS-enabled OS HTTP tooling (`powershell` with
//! `CREATE_NO_WINDOW` on Windows, `curl` on Unix), parses GitHub Releases API JSON,
//! strictly validates official `SalyyS1/SLClean` asset URLs, downloads the 2 MB NSIS
//! installer directly to `%TEMP%`, and launches in-place self-upgrade inside the app.
#![cfg_attr(not(windows), allow(dead_code))]

use serde::Serialize;
use std::process::Command;

pub const RELEASES_API_URL: &str = "https://api.github.com/repos/SalyyS1/SLClean/releases/latest";
pub const ALLOWED_URL_PREFIX: &str = "https://github.com/SalyyS1/SLClean/";
pub const ALLOWED_DOWNLOAD_PREFIX: &str = "https://github.com/SalyyS1/SLClean/releases/download/";

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_name: String,
    pub release_url: String,
    pub setup_url: Option<String>,
    pub portable_url: Option<String>,
    pub published_at: String,
    pub notes_preview: String,
}

/// Parses `v0.61.0`, `0.61.0-rc1`, etc. into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns `true` strictly when `latest` has a higher numeric `(major, minor, patch)` than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// Validates that a URL points strictly inside the official `SalyyS1/SLClean` GitHub repository.
pub fn validate_release_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    if !trimmed.starts_with(ALLOWED_URL_PREFIX) {
        return Err("Refusing to open non-SLClean URL".into());
    }
    // `%`, `\` và `..` bị chặn vì trình tải chuẩn hoá đường dẫn: `/SLClean/../../other/` hay
    // `%2e%2e` sẽ thoát khỏi tiền tố được phép dù chuỗi thô vẫn bắt đầu bằng nó.
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '&' | '|' | ';' | '`' | '%' | '\\' | '?' | '#' | '@')) {
        return Err("URL contains disallowed characters".into());
    }
    if trimmed[ALLOWED_URL_PREFIX.len()..].split('/').any(|seg| seg == ".." || seg == ".") {
        return Err("URL contains a relative path segment".into());
    }
    Ok(trimmed.to_string())
}

/// Validates an installer download URL for in-app auto-update (strictly `.exe` from official releases).
pub fn validate_installer_url(url: &str) -> Result<String, String> {
    let safe = validate_release_url(url)?;
    if !safe.starts_with(ALLOWED_DOWNLOAD_PREFIX) || !safe.to_ascii_lowercase().ends_with(".exe") {
        return Err("Refusing to auto-install non-official or non-EXE asset".into());
    }
    // Đúng dạng `releases/download/<tag>/<tên file>.exe`, không thêm cấp nào.
    let rest = &safe[ALLOWED_DOWNLOAD_PREFIX.len()..];
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() != 2 || parts.iter().any(|p| p.is_empty()) {
        return Err("Refusing installer URL outside releases/download/<tag>/<file>".into());
    }
    Ok(safe)
}

/// Tên file checksum mà `scripts/make-release-bundles.ps1` đăng kèm mỗi bản phát hành.
pub const CHECKSUM_ASSET: &str = "SHA256SUMS.txt";

/// URL `SHA256SUMS.txt` cùng bản phát hành với một URL installer đã kiểm, và tên file installer.
pub fn checksum_url_for(installer_url: &str) -> Result<(String, String), String> {
    let safe = validate_installer_url(installer_url)?;
    let (dir, file) = safe.rsplit_once('/').ok_or("Malformed installer URL")?;
    Ok((format!("{dir}/{CHECKSUM_ASSET}"), file.to_string()))
}

/// Mã SHA-256 (hex chữ thường) ghi cho `file_name` trong nội dung `SHA256SUMS.txt`
/// (dòng dạng `<hex>  <tên file>`, chấp nhận cả `*<tên>` kiểu sha256sum nhị phân và CRLF).
pub fn expected_sha256(sums: &str, file_name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, name) = line.trim().split_once(char::is_whitespace)?;
        let name = name.trim().trim_start_matches('*');
        (name == file_name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit())).then(|| hash.to_ascii_lowercase())
    })
}

/// SHA-256 của một file, đọc theo khối để installer lớn không chiếm RAM.
pub fn sha256_file(path: &std::path::Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Sanitizes a SemVer string into a safe filename token (digits & dots only).
pub fn sanitize_version_token(ver: &str) -> Result<String, String> {
    let clean = ver.trim().trim_start_matches(['v', 'V']);
    if parse_semver(clean).is_none() || !clean.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return Err(format!("Invalid version string: {ver}"));
    }
    Ok(clean.to_string())
}

/// Downloads the official Windows installer directly into `%TEMP%` and launches in-place upgrade.
/// Tải `url` về `dest` qua PowerShell (TLS 1.2, không cửa sổ). `url` phải đã qua kiểm tra.
#[cfg(windows)]
fn ps_download(url: &str, dest: &std::path::Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let dest_str = dest.to_string_lossy().replace('\'', "''");
    let ps = format!(
        "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
         $ProgressPreference = 'SilentlyContinue'; \
         Invoke-WebRequest -UseBasicParsing -TimeoutSec 90 \
         -Headers @{{'User-Agent'='SLClean-AutoUpdater'}} \
         -Uri '{url}' -OutFile '{dest_str}'"
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Không tải được bản cập nhật: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { "Tải bản cập nhật thất bại".into() } else { err });
    }
    Ok(())
}

/// Tải installer và `SHA256SUMS.txt` của cùng bản phát hành, chỉ chạy installer khi mã băm khớp.
/// Bản phát hành không có checksum cho file đó thì từ chối tự cài; người dùng tải tay từ trang
/// phát hành.
#[cfg(windows)]
pub fn download_and_install_update(url: &str, version: &str) -> Result<String, String> {
    let safe_url = validate_installer_url(url)?;
    let safe_ver = sanitize_version_token(version)?;
    let (sums_url, file_name) = checksum_url_for(&safe_url)?;
    let is_setup = safe_url.to_ascii_lowercase().contains("setup.exe");
    let dest = std::env::temp_dir().join(format!("SLClean-update-{safe_ver}.exe"));
    let sums_path = std::env::temp_dir().join(format!("SLClean-update-{safe_ver}-SHA256SUMS.txt"));

    ps_download(&safe_url, &dest)?;
    let verified = (|| -> Result<(), String> {
        let meta = std::fs::metadata(&dest).map_err(|e| format!("Không tìm thấy tệp cài đặt đã tải: {e}"))?;
        if meta.len() < 200_000 {
            return Err("Tệp cập nhật tải về quá nhỏ / không hợp lệ".into());
        }
        ps_download(&sums_url, &sums_path).map_err(|e| format!("Không tải được {CHECKSUM_ASSET} để kiểm tra bản cập nhật: {e}"))?;
        let sums = std::fs::read_to_string(&sums_path).map_err(|e| format!("Không đọc được {CHECKSUM_ASSET}: {e}"))?;
        let want = expected_sha256(&sums, &file_name)
            .ok_or_else(|| format!("{CHECKSUM_ASSET} không có mã băm cho {file_name}; hãy tải tay từ trang phát hành"))?;
        let got = sha256_file(&dest).map_err(|e| format!("Không băm được tệp đã tải: {e}"))?;
        if got != want {
            return Err(format!("Mã SHA-256 của bản cập nhật không khớp (mong đợi {want}, nhận {got}); đã huỷ cài đặt"));
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&sums_path);
    if let Err(e) = verified {
        let _ = std::fs::remove_file(&dest);
        return Err(e);
    }

    let mut launch = Command::new(&dest);
    if is_setup {
        launch.arg("/S");
    }
    launch
        .spawn()
        .map_err(|e| format!("Không khởi chạy được trình cài đặt cập nhật: {e}"))?;
    Ok(dest.to_string_lossy().to_string())
}

#[cfg(not(windows))]
pub fn download_and_install_update(url: &str, version: &str) -> Result<String, String> {
    let _ = validate_installer_url(url)?;
    let _ = sanitize_version_token(version)?;
    Err("In-app Windows EXE installer is only available on Windows".into())
}

/// Parses the JSON payload from `GET /repos/SalyyS1/SLClean/releases/latest`.
pub fn parse_github_release_json(current_version: &str, body: &str) -> Result<UpdateInfo, String> {
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| format!("Invalid GitHub JSON: {e}"))?;
    let tag = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .ok_or_else(|| "Missing tag_name in GitHub release payload".to_string())?;
    let latest_clean = tag.trim().trim_start_matches(['v', 'V']).to_string();
    let current_clean = current_version.trim().trim_start_matches(['v', 'V']).to_string();
    let release_name = v
        .get("name")
        .and_then(|x| x.as_str())
        .unwrap_or(tag)
        .to_string();
    let release_url = v
        .get("html_url")
        .and_then(|x| x.as_str())
        .unwrap_or("https://github.com/SalyyS1/SLClean/releases")
        .to_string();
    let published_at = v
        .get("published_at")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let notes_raw = v.get("body").and_then(|x| x.as_str()).unwrap_or("").trim();
    let notes_preview = notes_raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(4)
        .collect::<Vec<_>>()
        .join("\n");

    let mut setup_url = None;
    let mut portable_url = None;
    if let Some(assets) = v.get("assets").and_then(|x| x.as_array()) {
        for a in assets {
            let name = a.get("name").and_then(|x| x.as_str()).unwrap_or("").to_ascii_lowercase();
            let dl = a.get("browser_download_url").and_then(|x| x.as_str()).map(|s| s.to_string());
            if let Some(u) = dl {
                if validate_release_url(&u).is_err() {
                    continue;
                }
                if name.ends_with("-setup.exe") || name.ends_with("_setup.exe") {
                    setup_url = Some(u);
                } else if name.contains("portable") && name.ends_with(".exe") {
                    portable_url = Some(u);
                }
            }
        }
    }

    Ok(UpdateInfo {
        update_available: is_newer_version(&current_clean, &latest_clean),
        current_version: current_clean,
        latest_version: latest_clean,
        release_name,
        release_url,
        setup_url,
        portable_url,
        published_at,
        notes_preview,
    })
}

/// Fetches the latest published GitHub Release for SLClean and compares it to `CARGO_PKG_VERSION`.
pub fn check_latest_release() -> Result<UpdateInfo, String> {
    let body = fetch_latest_json()?;
    parse_github_release_json(env!("CARGO_PKG_VERSION"), &body)
}

#[cfg(windows)]
fn fetch_latest_json() -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let ps = format!(
        "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
         $r = Invoke-WebRequest -UseBasicParsing -TimeoutSec 8 \
         -Headers @{{'User-Agent'='SLClean-Updater';'Accept'='application/vnd.github+json'}} \
         -Uri '{RELEASES_API_URL}'; \
         [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
         Write-Output $r.Content"
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed to invoke PowerShell update check: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { "Update check failed (offline?)".into() } else { err });
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

#[cfg(not(windows))]
fn fetch_latest_json() -> Result<String, String> {
    let out = Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "8",
            "-H",
            "User-Agent: SLClean-Updater",
            "-H",
            "Accept: application/vnd.github+json",
            RELEASES_API_URL,
        ])
        .output()
        .map_err(|e| format!("Failed to invoke curl update check: {e}"))?;
    if !out.status.success() {
        return Err("Update check failed (offline?)".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Opens a validated SLClean GitHub release/download URL in the system default browser.
pub fn open_release_url(url: &str) -> Result<(), String> {
    let safe = validate_release_url(url)?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("cmd")
            .args(["/C", "start", "", &safe])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(&safe).spawn();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_and_github_release_parsing_work() {
        assert!(is_newer_version("0.60.1", "v0.61.0"));
        assert!(is_newer_version("0.60.1", "1.0.0"));
        assert!(!is_newer_version("0.61.0", "v0.61.0"));
        assert!(!is_newer_version("0.61.0", "v0.60.1"));

        let sample = r###"{
            "tag_name": "v0.62.0",
            "name": "SLClean v0.62.0 — Rem Aqua",
            "html_url": "https://github.com/SalyyS1/SLClean/releases/tag/v0.62.0",
            "published_at": "2026-11-25T10:00:00Z",
            "body": "## What's New\n- Auto update notifier\n- Faster Codex scanner",
            "assets": [
                { "name": "SLClean_0.62.0_x64-setup.exe", "browser_download_url": "https://github.com/SalyyS1/SLClean/releases/download/v0.62.0/SLClean_0.62.0_x64-setup.exe" },
                { "name": "SLClean-portable.exe", "browser_download_url": "https://github.com/SalyyS1/SLClean/releases/download/v0.62.0/SLClean-portable.exe" }
            ]
        }"###;
        let info = parse_github_release_json("0.61.0", sample).unwrap();
        assert!(info.update_available);
        assert_eq!(info.latest_version, "0.62.0");
        assert!(info.setup_url.as_deref().unwrap().ends_with("setup.exe"));
        assert!(info.portable_url.as_deref().unwrap().ends_with("portable.exe"));
        assert!(validate_release_url("https://github.com/SalyyS1/SLClean/releases/tag/v0.62.0").is_ok());
        assert!(validate_release_url("https://evil.example.com/payload.exe").is_err());
        assert!(validate_release_url("https://github.com/SalyyS1/SLClean/releases&calc.exe").is_err());
        assert!(validate_installer_url("https://github.com/SalyyS1/SLClean/releases/download/v0.63.0/SLClean_0.63.0_x64-setup.exe").is_ok());
        assert!(validate_installer_url("https://github.com/SalyyS1/SLClean/releases/tag/v0.63.0").is_err());
        assert!(validate_release_url("https://github.com/SalyyS1/SLClean/../../evil/repo/releases/download/v1/x.exe").is_err());
        assert!(validate_release_url("https://github.com/SalyyS1/SLClean/releases/download/%2e%2e/x.exe").is_err());
        assert!(validate_release_url(r"https://github.com/SalyyS1/SLClean/releases\..\x.exe").is_err());
        assert!(validate_release_url("https://github.com/SalyyS1/SLClean@evil.example.com/x.exe").is_err());
        assert!(validate_installer_url("https://github.com/SalyyS1/SLClean/releases/download/v1/extra/x.exe").is_err());
        assert!(validate_installer_url("https://github.com/SalyyS1/SLClean/releases/download//x.exe").is_err());
        assert_eq!(sanitize_version_token("v0.63.0").unwrap(), "0.63.0");
        assert!(sanitize_version_token("0.63.0;calc").is_err());
    }

    #[test]
    fn checksum_lookup_matches_release_sums_format() {
        let sums = "5b85135f9cbf6367e28c3b8ad80337548b45de4fc177cb5e9dca6fa74705cc83  SLClean-portable.exe\r\n\
                    5931EA98A5D94EB5FEBE07759D887DC9ECDBDAB597F78FA330412C32A874B194 *SLClean_0.63.0_x64-setup.exe\r\n";
        assert_eq!(expected_sha256(sums, "SLClean-portable.exe").as_deref(), Some("5b85135f9cbf6367e28c3b8ad80337548b45de4fc177cb5e9dca6fa74705cc83"));
        assert_eq!(expected_sha256(sums, "SLClean_0.63.0_x64-setup.exe").as_deref(), Some("5931ea98a5d94eb5febe07759d887dc9ecdbdab597f78fa330412c32a874b194"));
        assert_eq!(expected_sha256(sums, "SLClean_0.64.0_x64-setup.exe"), None);
        assert_eq!(expected_sha256("nothex  SLClean-portable.exe", "SLClean-portable.exe"), None);
        let (u, f) = checksum_url_for("https://github.com/SalyyS1/SLClean/releases/download/v0.63.0/SLClean_0.63.0_x64-setup.exe").unwrap();
        assert_eq!(u, "https://github.com/SalyyS1/SLClean/releases/download/v0.63.0/SHA256SUMS.txt");
        assert_eq!(f, "SLClean_0.63.0_x64-setup.exe");
    }

    #[test]
    fn sha256_file_hashes_known_content() {
        let p = std::env::temp_dir().join(format!("slclean-sha-{}", std::process::id()));
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(sha256_file(&p).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let _ = std::fs::remove_file(&p);
    }
}
