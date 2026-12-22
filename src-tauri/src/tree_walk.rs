//! Duyệt cây thư mục bằng nhiều thread. Mọi thread lấy việc từ một hàng đợi chung, nên một
//! nhánh khổng lồ không giữ chân một thread trong khi các thread khác ngồi chơi.
//!
//! Số thread phụ bị giới hạn chung cho cả app: nhiều cây được duyệt cùng lúc thì chia nhau hạn
//! mức đó, cây nào còn lại một mình sẽ được dùng hết.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::thread::Scope;

static HELPERS: AtomicUsize = AtomicUsize::new(0);

/// Hàng đợi ngắn hơn mức này thì thread đang có tự làm nhanh hơn là gọi thêm người.
const WORTH_A_HELPER: usize = 4;

/// Mở thư mục và file nghẽn trong nhân Windows: quá 8 thread thì chỉ tranh nhau, không nhanh hơn.
fn max_helpers() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(3, 8) - 1
}

struct Queue<T> {
    jobs: Vec<T>,
    /// Số việc đã lấy ra mà chưa xong; chúng còn có thể sinh thêm việc.
    active: usize,
}

struct Shared<T> {
    queue: Mutex<Queue<T>>,
    wake: Condvar,
}

/// Trả chỗ khi một việc kết thúc, kể cả khi nó panic, để các thread khác không chờ mãi.
struct Done<'a, T>(&'a Shared<T>);
impl<T> Drop for Done<'_, T> {
    fn drop(&mut self) {
        let mut q = self.0.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.active -= 1;
        if q.active == 0 && q.jobs.is_empty() {
            self.0.wake.notify_all();
        }
    }
}

struct Permit;
impl Permit {
    fn take() -> Option<Permit> {
        let max = max_helpers();
        HELPERS.fetch_update(Ordering::AcqRel, Ordering::Relaxed, |n| (n < max).then_some(n + 1)).ok().map(|_| Permit)
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        HELPERS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Chạy `visit` cho mọi việc trong `seeds` và mọi việc mà `visit` đẩy thêm. `after` chỉ chạy
/// trên thread gọi, sau mỗi việc nó tự làm, để báo tiến trình mà không cần khoá.
pub fn run<T: Send>(seeds: Vec<T>, visit: impl Fn(T, &mut Vec<T>) + Sync, mut after: impl FnMut()) {
    let shared = Shared { queue: Mutex::new(Queue { jobs: seeds, active: 0 }), wake: Condvar::new() };
    let step = |job: T| {
        let done = Done(&shared);
        let mut more = Vec::new();
        visit(job, &mut more);
        if !more.is_empty() {
            let many = more.len() > 1;
            shared.queue.lock().unwrap().jobs.append(&mut more);
            if many {
                shared.wake.notify_all();
            } else {
                shared.wake.notify_one();
            }
        }
        drop(done);
    };
    // Lấy một việc. Thread phụ không chờ: hết việc thì trả hạn mức lại cho cây khác.
    let next = |wait: bool| {
        let mut q = shared.queue.lock().unwrap();
        loop {
            if let Some(job) = q.jobs.pop() {
                q.active += 1;
                return Some((job, q.jobs.len()));
            }
            if q.active == 0 || !wait {
                return None;
            }
            q = shared.wake.wait(q).unwrap();
        }
    };
    std::thread::scope(|s| {
        while let Some((job, waiting)) = next(true) {
            call_helpers(s, waiting, &step, &next);
            step(job);
            after();
        }
    });
}

/// Thread phụ cũng gọi thêm người được, vì thread chính có thể đang kẹt ở một việc dài.
fn call_helpers<'s, T: Send>(s: &'s Scope<'s, '_>, waiting: usize, step: &'s (impl Fn(T) + Sync), next: &'s (impl Fn(bool) -> Option<(T, usize)> + Sync)) {
    for _ in 0..waiting / WORTH_A_HELPER {
        let Some(permit) = Permit::take() else { break };
        s.spawn(move || {
            let _permit = permit;
            while let Some((job, waiting)) = next(false) {
                call_helpers(s, waiting, step, next);
                step(job);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    #[test]
    fn every_job_and_its_children_run_once() {
        for _ in 0..50 {
            let sum = AtomicU64::new(0);
            // Cây nhị phân 1..=1023: con của n là 2n và 2n+1.
            run(vec![1u64], |n, more| {
                sum.fetch_add(n, Ordering::Relaxed);
                more.extend([2 * n, 2 * n + 1].into_iter().filter(|c| *c <= 1023));
            }, || {});
            assert_eq!(sum.into_inner(), 1023 * 1024 / 2);
        }
    }

    #[test]
    fn nested_walks_finish() {
        let n = AtomicU64::new(0);
        run((0..40).collect(), |_: u32, _| run((0..40).collect(), |_: u32, _| { n.fetch_add(1, Ordering::Relaxed); }, || {}), || {});
        assert_eq!(n.into_inner(), 1600);
    }
}
