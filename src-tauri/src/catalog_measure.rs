//! Đo các mục danh mục. Giao diện, CLI, MCP và báo cáo đều đi qua đây nên luôn ra cùng một số.

use crate::catalog::{existing_entries, CatalogEntry};
use crate::sizer::{measure, DirStats, Rules};
use crate::{parallel, CatalogItem};
use std::sync::atomic::AtomicBool;

pub fn measure_entry(entry: CatalogEntry, cancel: &AtomicBool, mut on_progress: impl FnMut(&CatalogEntry, &DirStats)) -> CatalogItem {
    let mut total = DirStats::default();
    for p in &entry.paths {
        let rules = Rules { excludes: &entry.excludes, min_age_hours: entry.min_age_hours, check_links: entry.shares_links };
        let st = measure(p, &rules, cancel, |partial| {
            let mut now = total;
            now.add(partial);
            on_progress(&entry, &now);
        });
        total.add(&st);
    }
    CatalogItem { entry, bytes: total.bytes, files: total.files, denied: total.denied, shared: total.shared, recent: total.recent }
}

/// Đo cả danh mục, mục lớn nhất đứng đầu.
pub fn measure_catalog() -> Vec<CatalogItem> {
    let cancel = AtomicBool::new(false);
    let mut items = parallel::map(existing_entries(), parallel::default_workers(), |e| measure_entry(e, &cancel, |_, _| {}));
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    items
}
