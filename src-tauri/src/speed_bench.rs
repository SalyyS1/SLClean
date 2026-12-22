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

/// Cần chạy bằng quyền quản trị: so danh mục đọc từ $MFT với cách liệt kê thường, từng thư mục.
#[test]
#[ignore]
fn index_matches_windows() {
    use std::sync::Mutex;
    for drive in ['C', 'D'] {
        let t = Instant::now();
        let v = match crate::volume_index::Volume::read(drive) {
            Ok(v) => v,
            Err(e) => {
                println!("{drive}: {e}");
                continue;
            }
        };
        println!("{drive}: index read in {:.2?}", t.elapsed());
        let t = Instant::now();
        // (thư mục, file so được, thư mục chỉ mục không có, khác nhau, byte theo Windows, byte theo chỉ mục)
        let sum = Mutex::new([0u64; 6]);
        let samples = Mutex::new(Vec::new());
        crate::tree_walk::run(vec![(PathBuf::from(format!("{drive}:\\")), 0u32)], |(dir, depth), more| {
            if t.elapsed().as_secs() > 20 {
                return;
            }
            let Ok(mut live) = crate::disk_entries::list(&dir) else { return };
            more.extend(live.iter().filter(|e| e.is_dir && !e.is_link).map(|e| (dir.join(&e.name), depth + 1)));
            let Some(mut ours) = v.list(&dir) else {
                sum.lock().unwrap()[2] += 1;
                samples.lock().unwrap().push(format!("missing folder {}", dir.display()));
                return;
            };
            live.sort_by(|a, b| a.name.cmp(&b.name));
            ours.sort_by(|a, b| a.name.cmp(&b.name));
            let key = |e: &crate::disk_entries::DiskEntry| (e.name.clone(), e.is_dir, e.is_link, e.allocated, e.file_id, e.modified, e.created);
            let mut s = sum.lock().unwrap();
            s[0] += 1;
            s[1] += live.len() as u64;
            s[4] += live.iter().map(|e| e.allocated).sum::<u64>();
            s[5] += ours.iter().map(|e| e.allocated).sum::<u64>();
            drop(s);
            if live.iter().map(key).eq(ours.iter().map(key)) {
                return;
            }
            let by: std::collections::HashMap<_, _> = ours.iter().map(|e| (&e.name, key(e))).collect();
            for e in &live {
                let mine = by.get(&e.name);
                if mine != Some(&key(e)) {
                    sum.lock().unwrap()[3] += 1;
                    samples.lock().unwrap().push(format!("{} | windows {:?} | index {:?}", dir.display(), key(e), mine.map(|m| (m.1, m.2, m.3, m.4, m.5, m.6))));
                }
            }
            let names: std::collections::HashSet<_> = live.iter().map(|e| &e.name).collect();
            for e in ours.iter().filter(|e| !names.contains(&e.name)) {
                sum.lock().unwrap()[3] += 1;
                samples.lock().unwrap().push(format!("{} | only in index {:?}", dir.display(), key(e)));
            }
        }, || {});
        println!("{drive}: compared [folders, entries, missing, different, bytes windows, bytes index] {:?} in {:.1?}", sum.lock().unwrap(), t.elapsed());
        let all = samples.lock().unwrap();
        for s in all.iter().filter(|s| s.starts_with("missing")).take(5) {
            println!("   {s}");
        }
        for s in all.iter().step_by((all.len() / 30).max(1)) {
            println!("   {s}");
        }
    }
}

/// Đưa hai thư mục thử vào Thùng rác rồi gỡ đúng chúng ra khỏi đó.
#[test]
#[ignore]
fn trash_takes_a_batch() {
    let root = std::env::temp_dir().join(format!("slclean-trash-{}", std::process::id()));
    for d in 0..40 {
        std::fs::create_dir_all(root.join(format!("d{d}/e"))).unwrap();
        std::fs::write(root.join(format!("d{d}/e/f")), vec![1u8; 8192]).unwrap();
    }
    let item = cleaner::CleanItem { id: "t".into(), paths: vec![root.clone()], keep_root: true, excludes: vec![], min_age_hours: 0 };
    let t = Instant::now();
    let r = cleaner::clean_one(&item, true);
    println!("trash 40 folders {:.2?} {r:?}", t.elapsed());
    assert_eq!((r.removed, r.skipped, r.freed), (40, 0, 40 * 8192));
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    let mine: Vec<_> = trash::os_limited::list().unwrap().into_iter().filter(|i| i.original_parent == root).collect();
    assert_eq!(mine.len(), 40);
    trash::os_limited::purge_all(mine).unwrap();
    std::fs::remove_dir(&root).unwrap();
}
