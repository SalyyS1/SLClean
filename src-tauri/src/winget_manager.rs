//! Graphical WinGet outdated-package scanner and silent 1-click updater.

use serde::Serialize;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WingetUpgrade {
    pub name: String,
    pub id: String,
    pub current_version: String,
    pub available_version: String,
    pub source: String,
}

fn is_separator_line(line: &str) -> bool {
    let t = line.trim();
    t.len() >= 20 && t.bytes().all(|b| b == b'-')
}

/// Detect starting character column positions of 5 tabular columns from the header row
/// directly above the `----` separator. Works across English and localized WinGet headers.
fn detect_columns(header: &str) -> Option<Vec<usize>> {
    let chars: Vec<char> = header.chars().collect();
    let mut cols = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        cols.push(i);
        while i < chars.len() {
            if chars[i].is_whitespace() {
                let mut ws = i;
                while ws < chars.len() && chars[ws].is_whitespace() {
                    ws += 1;
                }
                if ws - i >= 2 || ws >= chars.len() {
                    i = ws;
                    break;
                }
                i = ws;
            } else {
                i += 1;
            }
        }
    }
    if cols.len() >= 4 {
        Some(cols)
    } else {
        None
    }
}

fn slice_col(chars: &[char], start: usize, end: Option<usize>) -> String {
    if start >= chars.len() {
        return String::new();
    }
    let stop = end.map(|e| e.min(chars.len())).unwrap_or(chars.len());
    if stop <= start {
        return String::new();
    }
    chars[start..stop].iter().collect::<String>().trim().to_string()
}

/// Parse `winget upgrade` stdout into structured package upgrade items.
pub fn parse_winget_upgrade_table(stdout: &str) -> Vec<WingetUpgrade> {
    // WinGet uses carriage returns for spinner frames; keep only the final segment per line.
    let lines: Vec<String> = stdout
        .lines()
        .map(|raw| raw.rsplit('\r').next().unwrap_or(raw).to_string())
        .collect();

    let Some(sep_idx) = lines.iter().position(|l| is_separator_line(l)) else {
        return Vec::new();
    };
    if sep_idx == 0 {
        return Vec::new();
    }

    let Some(cols) = detect_columns(&lines[sep_idx - 1]) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for line in &lines[sep_idx + 1..] {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if is_separator_line(trimmed) {
            break;
        }
        // Footer lines like "3 upgrades available." or localized equivalents start with a digit
        // or have no valid package ID in column 1.
        let chars: Vec<char> = line.chars().collect();
        let name = slice_col(&chars, cols[0], cols.get(1).copied());
        let id = slice_col(&chars, cols[1], cols.get(2).copied());
        let current_version = slice_col(&chars, cols[2], cols.get(3).copied());
        let available_version = slice_col(&chars, cols[3], cols.get(4).copied());
        let source = if let Some(&src_col) = cols.get(4) {
            slice_col(&chars, src_col, None)
        } else {
            "winget".to_string()
        };

        if id.is_empty() || id.contains(' ') || available_version.is_empty() {
            continue;
        }
        if current_version.eq_ignore_ascii_case("unknown") && available_version.eq_ignore_ascii_case("unknown") {
            continue;
        }

        out.push(WingetUpgrade {
            name: if name.is_empty() { id.clone() } else { name },
            id,
            current_version,
            available_version,
            source: if source.is_empty() { "winget".into() } else { source },
        });
    }
    out
}

pub fn is_valid_package_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 160
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
}

#[cfg(windows)]
pub fn scan_upgrades() -> Result<Vec<WingetUpgrade>, String> {
    let output = std::process::Command::new("winget")
        .args([
            "upgrade",
            "--accept-source-agreements",
            "--disable-interactivity",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("winget-unavailable: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_winget_upgrade_table(&stdout))
}

#[cfg(not(windows))]
pub fn scan_upgrades() -> Result<Vec<WingetUpgrade>, String> {
    Ok(Vec::new())
}

#[cfg(windows)]
pub fn upgrade_package(pkg_id: Option<&str>) -> Result<String, String> {
    let mut cmd = std::process::Command::new("winget");
    cmd.arg("upgrade");
    if let Some(id) = pkg_id {
        let trimmed = id.trim();
        if !is_valid_package_id(trimmed) {
            return Err("invalid-package-id".into());
        }
        cmd.args(["--id", trimmed, "--exact"]);
    } else {
        cmd.arg("--all");
    }
    cmd.args([
        "--silent",
        "--accept-package-agreements",
        "--accept-source-agreements",
        "--disable-interactivity",
    ]);
    let output = cmd
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("winget-launch-failed: {e}"))?;

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if output.status.success() {
        Ok(if stdout.is_empty() { "ok".into() } else { stdout })
    } else {
        let msg = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout.lines().last().unwrap_or("winget-upgrade-failed").to_string()
        } else {
            format!("winget-exit-{}", output.status.code().unwrap_or(-1))
        };
        Err(msg)
    }
}

#[cfg(not(windows))]
pub fn upgrade_package(pkg_id: Option<&str>) -> Result<String, String> {
    if let Some(id) = pkg_id {
        if !is_valid_package_id(id.trim()) {
            return Err("invalid-package-id".into());
        }
    }
    Ok("ok".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_winget_upgrade_output_with_spinners() {
        let sample = "\r   - \r   \\ \rName                           Id                            Version        Available      Source\n\
-------------------------------------------------------------------------------------------------\n\
Git                            Git.Git                       2.45.2         2.47.1         winget\n\
Visual Studio Code             Microsoft.VisualStudioCode    1.93.0         1.96.2         winget\n\
7-Zip 24.08 (x64)              7zip.7zip                     24.08          24.09          winget\n\
3 upgrades available.\n\n\
The following packages have an upgrade available, but require explicit targeting:\n";

        let items = parse_winget_upgrade_table(sample);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].id, "Git.Git");
        assert_eq!(items[0].current_version, "2.45.2");
        assert_eq!(items[0].available_version, "2.47.1");
        assert_eq!(items[1].name, "Visual Studio Code");
        assert_eq!(items[2].id, "7zip.7zip");
        assert_eq!(items[2].source, "winget");
    }

    #[test]
    fn returns_empty_when_no_upgrades_table_present() {
        let sample = "No installed package found matching input criteria.\n";
        assert!(parse_winget_upgrade_table(sample).is_empty());
    }

    #[test]
    fn validates_package_id_characters() {
        assert!(is_valid_package_id("Microsoft.VisualStudioCode"));
        assert!(is_valid_package_id("7zip.7zip"));
        assert!(!is_valid_package_id(""));
        assert!(!is_valid_package_id("foo & calc.exe"));
        assert!(!is_valid_package_id("foo;rm -rf"));
    }
}
