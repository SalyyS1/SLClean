//! Đo tốc độ trên máy thật: `cargo test speed_ -- --ignored --nocapture --test-threads=1`
use crate::{artifacts, big_files, catalog, catalog_measure, cleaner, project_roots, settings};
use std::path::PathBuf;
use std::sync::{atomic::AtomicBool, Arc};
use std::time::Instant;

#[test]
#[ignore]
fn speed_scan() {
    // Như lúc app mở: hai phần quét chạy cùng nhau.
    let start = Instant::now();
    std::thread::scope(|s| {
        s.spawn(|| {
            let items = catalog_measure::measure_catalog();
            println!("catalog done at {:.2?}, {} bytes", start.elapsed(), items.iter().map(|x| x.bytes).sum::<u64>());
        });
        s.spawn(|| {
            let r = catalog::Roots::detect().unwrap();
            let known: Vec<PathBuf> = catalog::existing_entries().into_iter().filter(|e| e.group != "temp").flat_map(|e| e.paths).collect();
            let plan = project_roots::plan(&r, &settings::load_offline(), &known);
            println!("planned at {:.2?}", start.elapsed());
            let a = artifacts::find_artifacts(&plan, &Arc::new(AtomicBool::new(false)), |_| {});
            println!("artifacts done at {:.2?}, {} folders, {} bytes", start.elapsed(), a.len(), a.iter().map(|x| x.bytes).sum::<u64>());
        });
    });
}

#[test]
#[ignore]
fn speed_disk_map() {
    let roots: Vec<PathBuf> = crate::drives::list_drives().into_iter().map(|d| PathBuf::from(format!("{}\\", d.mount))).collect();
    let t = Instant::now();
    let s = big_files::scan(&roots, &[], big_files::DEFAULT_THRESHOLD, &AtomicBool::new(false), |_| {}, |_| {});
    println!("disk map {:.2?} files {} bytes {} denied {}", t.elapsed(), s.scanned_files, s.scanned_bytes, s.denied);
}

#[test]
#[ignore]
fn speed_delete() {
    let root = std::env::temp_dir().join(format!("slclean-speed-{}", std::process::id()));
    for d in 0..200 {
        let dir = root.join(format!("a{}/b{d}", d % 10));
        std::fs::create_dir_all(&dir).unwrap();
        for f in 0..100 {
            std::fs::write(dir.join(format!("f{f}.js")), [b'x'; 2000]).unwrap();
        }
    }
    let item = cleaner::CleanItem { id: "t".into(), paths: vec![root.clone()], keep_root: false, excludes: vec![], min_age_hours: 0 };
    let t = Instant::now();
    let r = cleaner::clean_one(&item, false);
    println!("delete 20000 files {:.2?} {r:?}", t.elapsed());
    assert!(!root.exists());
}
