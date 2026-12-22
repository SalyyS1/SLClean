//! Tìm artifact build có thể tạo lại (node_modules, target, build, ...) dưới các gốc trong
//! `ScanPlan`. Không bao giờ đi sâu vào artifact đã tìm thấy hoặc .git, nên quét nhanh kể cả
//! khi đi cả ổ đĩa. Mỗi artifact được đối chiếu với "dấu hiệu dự án" bên cạnh nó (Cargo.toml
//! cạnh `target`, build.gradle cạnh `build`, ...) để không nhầm thư mục thường có tên trùng.

use crate::disk_entries::list;
use crate::project_roots::{is_blocked_root_child, ScanPlan};
use crate::sizer::{measure, path_key, Rules};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Serialize)]
pub struct Artifact {
    pub path: PathBuf,
    /// Thư mục dự án chứa artifact (cha trực tiếp).
    pub project: PathBuf,
    pub kind: String,
    pub tool: String,
    pub bytes: u64,
    pub files: u64,
    /// Lần ghi mới nhất bên trong (giây epoch) để UI gợi ý "lâu không đụng".
    pub modified: u64,
}

/// Tên thư mục luôn là artifact, không cần dấu hiệu bên cạnh.
const ALWAYS: &[(&str, &str)] = &[
    ("__pycache__", "Python"),
    (".gradle", "Gradle (project)"),
    (".kotlin", "Kotlin"),
    (".next", "Next.js"),
    (".nuxt", "Nuxt"),
    (".turbo", "Turborepo"),
    (".parcel-cache", "Parcel"),
    (".svelte-kit", "SvelteKit"),
    (".astro", "Astro"),
    (".wrangler", "Cloudflare Wrangler"),
    (".vercel", "Vercel"),
    (".angular", "Angular"),
    (".vite", "Vite"),
    (".mypy_cache", "mypy"),
    (".pytest_cache", "pytest"),
    (".ruff_cache", "ruff"),
    (".dart_tool", "Dart"),
];

const SKIP: &[&str] = &[".git", ".hg", ".svn", "$RECYCLE.BIN", "System Volume Information"];

/// File Cargo luôn ghi ở gốc thư mục output, cùng với `CACHEDIR.TAG`.
const CARGO_MARK: &str = ".rustc_info.json";

fn has_any(dir: &Path, names: &[&str]) -> bool {
    names.iter().any(|n| dir.join(n).exists())
}

fn has_ext(dir: &Path, ext: &str) -> bool {
    std::fs::read_dir(dir)
        .map(|it| it.flatten().any(|e| e.path().extension().map(|x| x == ext).unwrap_or(false)))
        .unwrap_or(false)
}

/// Trả về tên công cụ nếu `name` là artifact hợp lệ trong thư mục cha `parent`.
fn classify(name: &str, parent: &Path, path: &Path) -> Option<&'static str> {
    if name == "node_modules" {
        // Bản cài Node (nvm/fnm/volta, msys) cũng có node_modules chứa npm: không phải artifact.
        let node_install = !parent.join("package.json").is_file() && path.join("npm/bin/npm-cli.js").is_file();
        return if node_install { None } else { Some("npm / pnpm / yarn") };
    }
    if let Some((_, tool)) = ALWAYS.iter().find(|(n, _)| *n == name) {
        return Some(tool);
    }
    match name {
        "target" if has_any(parent, &["Cargo.toml"]) => Some("Cargo"),
        "target" if has_any(parent, &["pom.xml"]) => Some("Maven"),
        "build" if has_any(parent, &["build.gradle", "build.gradle.kts", "settings.gradle", "settings.gradle.kts", "gradlew", "pom.xml", "CMakeLists.txt", "package.json", "meson.build"]) => Some("Gradle / Maven / CMake"),
        "out" if has_any(parent, &["package.json", "tsconfig.json", "build.gradle", "build.gradle.kts", ".idea"]) || has_ext(parent, "iml") => Some("IDE / TS output"),
        "dist" if has_any(parent, &["package.json", "pyproject.toml", "setup.py", "vite.config.ts", "vite.config.js"]) => Some("bundler output"),
        "bin" | "obj" if has_ext(parent, "csproj") || has_ext(parent, "sln") || has_ext(parent, "fsproj") => Some(".NET"),
        ".venv" | "venv" | "env" if path.join("pyvenv.cfg").is_file() => Some("Python venv"),
        "Library" | "Temp" if parent.join("Assets").is_dir() && parent.join("ProjectSettings").is_dir() => Some("Unity"),
        ".terraform" if has_ext(parent, "tf") => Some("Terraform"),
        ".zig-cache" | "zig-cache" | "zig-out" if has_any(parent, &["build.zig"]) => Some("Zig"),
        n if n.starts_with("cmake-build-") && has_any(parent, &["CMakeLists.txt"]) => Some("CMake (CLion)"),
        _ => None,
    }
}

fn is_artifact_name(name: &str) -> bool {
    name == "node_modules"
        || ALWAYS.iter().any(|(n, _)| *n == name)
        || matches!(name, "target" | "build" | "out" | "dist" | "bin" | "obj" | ".venv" | "venv" | "env" | "Library" | "Temp" | ".terraform" | ".zig-cache" | "zig-cache" | "zig-out")
        || name.starts_with("cmake-build-")
}

/// Thư mục chương trình đã cài theo bố cục Electron (`…\resources\app\…`, `*.asar.unpacked`)
/// hoặc toolchain (msys/mingw). VS Code và Cursor ship sẵn `out`, `dist`, `node_modules` ở đó:
/// `npm install` không tạo lại được và xoá là hỏng editor, nên không bao giờ coi là artifact.
fn inside_installed_app(path: &Path) -> bool {
    let s = path.to_string_lossy().replace('\\', "/");
    let norm = Path::new(&s);
    let parts: Vec<String> = norm.components().map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase()).collect();
    parts.windows(2).any(|w| w[0] == "resources" && w[1] == "app")
        || parts.iter().any(|p| p.ends_with(".asar.unpacked"))
        || parts.iter().any(|p| matches!(p.as_str(), "msys64" | "msys2" | "cygwin64" | "mingw64" | "mingw32" | "ucrt64" | "clang64" | "program files" | "program files (x86)" | "windowsapps"))
}

/// Artifact đã nhận diện nhưng chưa đo dung lượng.
struct Candidate {
    path: PathBuf,
    parent: PathBuf,
    name: String,
    tool: &'static str,
}

/// pnpm, bun và uv cài gói bằng hardlink từ kho chung: xoá thư mục này chỉ lấy lại phần không còn
/// tên nào trong kho.
fn links_to_a_store(name: &str, path: &Path) -> bool {
    match name {
        "node_modules" => has_any(path, &[".pnpm", ".modules.yaml", ".bun"]),
        ".venv" | "venv" | "env" => std::fs::read_to_string(path.join("pyvenv.cfg")).is_ok_and(|t| t.lines().any(|l| l.starts_with("uv"))),
        _ => false,
    }
}

/// Số cấp thư mục tìm dự án, tính từ gốc quét.
const MAX_DEPTH: usize = 9;

enum Job {
    /// Một thư mục cần xem các con; số là độ sâu so với gốc quét, 0 là chính gốc.
    Look(PathBuf, usize),
    Measure(Candidate),
}

/// Tìm và đo cùng lúc trên một hàng đợi: cắt nhánh ngay tại artifact/.git/thư mục bị chặn, và
/// artifact vừa thấy được đo rồi báo luôn, không đợi đi hết ổ đĩa.
pub fn find_artifacts(plan: &ScanPlan, cancel: &Arc<AtomicBool>, on_found: impl Fn(&Artifact) + Sync) -> Vec<Artifact> {
    // Đi từ trên xuống nên chỉ cần so đúng thư mục bị loại, không phải thử từng tiền tố.
    let excluded: HashSet<String> = plan.excluded.iter().map(|p| path_key(p)).collect();
    let found = Mutex::new(Vec::new());
    let visit = |job: Job, more: &mut Vec<Job>| {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        match job {
            Job::Look(dir, depth) => look(&dir, depth, &excluded, more),
            Job::Measure(c) => {
                let inside: Vec<PathBuf> = plan.excluded.iter().filter(|ex| crate::project_roots::is_under(ex, &c.path)).cloned().collect();
                let rules = Rules { excludes: &inside, check_links: links_to_a_store(&c.name, &c.path), ..Rules::default() };
                let stats = measure(&c.path, &rules, cancel, |_| {});
                // Bị huỷ giữa chừng thì con số chỉ là một phần, không nêu.
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let art = Artifact { path: c.path, project: c.parent, kind: c.name, tool: c.tool.to_string(), bytes: stats.bytes, files: stats.files, modified: stats.newest };
                on_found(&art);
                found.lock().unwrap().push(art);
            }
        }
    };
    crate::tree_walk::run(plan.roots.iter().map(|r| Job::Look(r.clone(), 0)).collect(), visit, || {});
    let mut found = found.into_inner().unwrap();
    found.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    found
}

fn look(dir: &Path, depth: usize, excluded: &HashSet<String>, more: &mut Vec<Job>) {
    let Ok(entries) = list(dir) else { return };
    let is_root = depth == 0;
    let at_drive_root = is_root && dir.parent().is_none();
    // Thư mục output của Cargo ở bất kỳ tên và chỗ nào (CARGO_TARGET_DIR).
    let has = |n: &str| entries.iter().any(|e| !e.is_dir && e.name == n);
    if !is_root && has(CARGO_MARK) && has("CACHEDIR.TAG") {
        if let (Some(parent), Some(name)) = (dir.parent(), dir.file_name()) {
            if !inside_installed_app(dir) {
                more.push(Job::Measure(Candidate { path: dir.to_path_buf(), parent: parent.to_path_buf(), name: name.to_string_lossy().into_owned(), tool: "Cargo" }));
            }
        }
        return;
    }
    for e in entries.iter().filter(|e| e.is_dir && !e.is_link) {
        let name = e.name.to_string_lossy();
        if SKIP.contains(&name.as_ref()) || (is_root && is_blocked_root_child(&name, at_drive_root)) {
            continue;
        }
        let path = dir.join(&e.name);
        if excluded.contains(&path_key(&path)) {
            continue;
        }
        if is_artifact_name(&name) {
            if let Some(tool) = classify(&name, dir, &path) {
                if !inside_installed_app(&path) {
                    more.push(Job::Measure(Candidate { path, parent: dir.to_path_buf(), name: name.into_owned(), tool }));
                }
                continue;
            }
        }
        if depth + 1 < MAX_DEPTH {
            more.push(Job::Look(path, depth + 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// `run` của plugin Minecraft chứa thế giới, dữ liệu người chơi và cấu hình: build lại không có.
    #[test]
    fn a_minecraft_test_server_is_not_build_output() {
        let base = std::env::temp_dir().join(format!("slclean-run-server-{}", std::process::id()));
        fs::create_dir_all(base.join("run/world")).unwrap();
        fs::write(base.join("build.gradle.kts"), "").unwrap();
        fs::write(base.join("run/eula.txt"), "eula=true").unwrap();
        assert!(!is_artifact_name("run"));
        assert_eq!(classify("run", &base, &base.join("run")), None);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn program_files_of_installed_editors_are_not_artifacts() {
        for p in [
            r"D:\Work\cursor\resources\app\node_modules",
            r"D:\Work\Microsoft VS Code\1b6a188127\resources\app\out",
            r"D:\Work\Microsoft VS Code\1b6a188127\resources\app\extensions\copilot\dist",
            r"D:\Work\Microsoft VS Code\1b6a188127\resources\app\node_modules.asar.unpacked\node-pty\build",
            r"C:\msys64\mingw64\lib\node_modules",
            r"C:\Program Files\nodejs\node_modules",
        ] {
            assert!(inside_installed_app(Path::new(p)), "{p}");
        }
        for p in [r"D:\Project\VNClientPortal\node_modules", r"D:\Project\slclean\src-tauri\target", r"D:\Project\x\src\main\resources\build"] {
            assert!(!inside_installed_app(Path::new(p)), "{p}");
        }
    }

    #[test]
    fn scan_finds_artifacts_and_respects_exclusions() {
        let root = std::env::temp_dir().join(format!("slclean-art-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // Dự án npm hợp lệ, dự án cargo hợp lệ, thư mục "target" không có Cargo.toml, và một
        // dự án bị loại trừ.
        fs::create_dir_all(root.join("web/node_modules/pkg")).unwrap();
        fs::write(root.join("web/package.json"), "{}").unwrap();
        fs::write(root.join("web/node_modules/pkg/i.js"), "1").unwrap();
        fs::create_dir_all(root.join("rs/target/debug")).unwrap();
        fs::write(root.join("rs/Cargo.toml"), "[package]").unwrap();
        fs::write(root.join("rs/target/debug/a.bin"), vec![0u8; 8192]).unwrap();
        fs::create_dir_all(root.join("plain/target")).unwrap();
        fs::create_dir_all(root.join("keep/node_modules")).unwrap();
        fs::write(root.join("keep/package.json"), "{}").unwrap();
        // Output của Cargo đặt chỗ khác qua CARGO_TARGET_DIR: tên lạ, không có Cargo.toml bên cạnh.
        fs::create_dir_all(root.join("elsewhere/rust-out/debug")).unwrap();
        for f in ["CACHEDIR.TAG", ".rustc_info.json", "debug/x"] {
            fs::write(root.join("elsewhere/rust-out").join(f), "x").unwrap();
        }
        let plan = ScanPlan { roots: vec![root.clone()], excluded: vec![root.join("keep")] };
        let found = find_artifacts(&plan, &Arc::new(AtomicBool::new(false)), |_| {});
        let kinds: Vec<(String, String)> = found.iter().map(|a| (a.project.file_name().unwrap().to_string_lossy().to_string(), a.kind.clone())).collect();
        assert!(kinds.contains(&("web".into(), "node_modules".into())), "{kinds:?}");
        assert!(kinds.contains(&("rs".into(), "target".into())), "{kinds:?}");
        assert_eq!(kinds.iter().filter(|k| **k == ("elsewhere".into(), "rust-out".into())).count(), 1, "{kinds:?}");
        assert_eq!(kinds.iter().filter(|(p, _)| p == "rs").count(), 1, "{kinds:?}");
        assert!(!kinds.iter().any(|(p, _)| p == "plain"), "{kinds:?}");
        assert!(!kinds.iter().any(|(p, _)| p == "keep"), "{kinds:?}");
        assert_eq!(found.iter().find(|a| a.kind == "target").unwrap().bytes, 8192);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn node_install_is_not_an_artifact() {
        let root = std::env::temp_dir().join(format!("slclean-nodeinst-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("v22/node_modules/npm/bin")).unwrap();
        fs::write(root.join("v22/node_modules/npm/bin/npm-cli.js"), "").unwrap();
        assert!(classify("node_modules", &root.join("v22"), &root.join("v22/node_modules")).is_none());
        fs::write(root.join("v22/package.json"), "{}").unwrap();
        assert!(classify("node_modules", &root.join("v22"), &root.join("v22/node_modules")).is_some());
        let _ = fs::remove_dir_all(&root);
    }
}
