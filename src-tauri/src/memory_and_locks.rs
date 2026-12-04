//! Native RAM optimizer (Working-Set + Standby List purge), live process monitor,
//! and Restart Manager file-lock hunter for Windows.

use serde::Serialize;
use std::path::Path;
use sysinfo::{MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System, UpdateKind};

#[derive(Clone, Debug, Serialize)]
pub struct MemoryStats {
    pub total_phys_bytes: u64,
    pub avail_phys_bytes: u64,
    pub used_phys_bytes: u64,
    pub used_pct: f64,
    pub commit_total_bytes: u64,
    pub commit_limit_bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MemoryTrimResult {
    pub before_used_bytes: u64,
    pub after_used_bytes: u64,
    pub freed_bytes: u64,
    pub trimmed_processes: u32,
    pub standby_purged: bool,
    pub elevated: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProcessEntry {
    pub pid: u32,
    pub name: String,
    pub exe_path: String,
    pub memory_bytes: u64,
    pub cpu_pct: f32,
    pub protected_system: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct LockingProcess {
    pub pid: u32,
    pub name: String,
    pub app_type: String,
    pub restartable: bool,
}

const PROTECTED_PROCESSES: &[&str] = &[
    "system",
    "system idle process",
    "registry",
    "memcompression",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "lsaiso.exe",
    "winlogon.exe",
    "dwm.exe",
    "svchost.exe",
    "fontdrvhost.exe",
    "sihost.exe",
    "ctfmon.exe",
    "audiodg.exe",
    "securityhealthservice.exe",
    "msmpeng.exe",
    "ntoskrnl.exe",
    "slclean.exe",
];

pub fn is_protected_process_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    PROTECTED_PROCESSES.contains(&lower.as_str())
}

pub fn build_memory_stats(total: u64, avail: u64, commit_total: u64, commit_limit: u64) -> MemoryStats {
    let used = total.saturating_sub(avail);
    let used_pct = if total > 0 {
        ((used as f64 / total as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    MemoryStats {
        total_phys_bytes: total,
        avail_phys_bytes: avail,
        used_phys_bytes: used,
        used_pct,
        commit_total_bytes: commit_total,
        commit_limit_bytes: commit_limit,
    }
}

#[cfg(not(windows))]
pub fn query_memory_stats() -> MemoryStats {
    let sys = System::new_with_specifics(
        RefreshKind::nothing().with_memory(MemoryRefreshKind::everything()),
    );
    let total = sys.total_memory();
    let avail = sys.available_memory();
    let commit_limit = total.saturating_add(sys.total_swap());
    let commit_total = sys.used_memory().saturating_add(sys.used_swap());
    build_memory_stats(total, avail, commit_total, commit_limit)
}

#[cfg(windows)]
pub fn query_memory_stats() -> MemoryStats {
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
    }

    let mut ms = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut ms) != 0 };
    if ok {
        let commit_used = ms.ull_total_page_file.saturating_sub(ms.ull_avail_page_file);
        build_memory_stats(ms.ull_total_phys, ms.ull_avail_phys, commit_used, ms.ull_total_page_file)
    } else {
        let sys = System::new_with_specifics(
            RefreshKind::nothing().with_memory(MemoryRefreshKind::everything()),
        );
        build_memory_stats(sys.total_memory(), sys.available_memory(), sys.used_memory(), sys.total_memory())
    }
}

#[cfg(windows)]
mod win_mem {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    type Handle = *mut c_void;
    type Hmodule = *mut c_void;

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const PROCESS_SET_QUOTA: u32 = 0x0100;
    const TOKEN_ADJUST_PRIVILEGES: u32 = 0x0020;
    const TOKEN_QUERY: u32 = 0x0008;
    const SE_PRIVILEGE_ENABLED: u32 = 0x0000_0002;
    const SYSTEM_MEMORY_LIST_INFORMATION: u32 = 80;
    const MEMORY_FLUSH_MODIFIED_LIST: i32 = 3;
    const MEMORY_PURGE_STANDBY_LIST: i32 = 4;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Luid {
        low_part: u32,
        high_part: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct LuidAndAttributes {
        luid: Luid,
        attributes: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct TokenPrivileges {
        privilege_count: u32,
        privileges: [LuidAndAttributes; 1],
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> Handle;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn CloseHandle(h: Handle) -> i32;
        fn SetProcessWorkingSetSizeEx(h: Handle, min: usize, max: usize, flags: u32) -> i32;
        fn GetModuleHandleW(name: *const u16) -> Hmodule;
        fn LoadLibraryW(name: *const u16) -> Hmodule;
        fn FreeLibrary(h: Hmodule) -> i32;
        fn GetProcAddress(h: Hmodule, name: *const u8) -> *const c_void;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(proc_h: Handle, access: u32, out: *mut Handle) -> i32;
        fn LookupPrivilegeValueW(sys: *const u16, name: *const u16, luid: *mut Luid) -> i32;
        fn AdjustTokenPrivileges(
            token: Handle,
            disable_all: i32,
            new_state: *const TokenPrivileges,
            buf_len: u32,
            prev: *mut c_void,
            ret_len: *mut u32,
        ) -> i32;
    }

    fn wide_str(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn enable_privilege(priv_name: &str) -> bool {
        unsafe {
            let mut token: Handle = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let mut luid = Luid::default();
            let wide = wide_str(priv_name);
            let ok = LookupPrivilegeValueW(std::ptr::null(), wide.as_ptr(), &mut luid) != 0 && {
                let tp = TokenPrivileges {
                    privilege_count: 1,
                    privileges: [LuidAndAttributes {
                        luid,
                        attributes: SE_PRIVILEGE_ENABLED,
                    }],
                };
                AdjustTokenPrivileges(
                    token,
                    0,
                    &tp,
                    std::mem::size_of::<TokenPrivileges>() as u32,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                ) != 0
            };
            CloseHandle(token);
            ok
        }
    }

    pub fn trim_working_sets() -> u32 {
        let mut sys = System::new();
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );
        let self_pid = std::process::id();
        let mut trimmed = 0u32;
        for (pid, proc_info) in sys.processes() {
            let raw_pid = pid.as_u32();
            if raw_pid <= 4 || raw_pid == self_pid {
                continue;
            }
            let name = proc_info.name().to_string_lossy();
            if is_protected_process_name(&name) {
                continue;
            }
            unsafe {
                let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, 0, raw_pid);
                if !handle.is_null() {
                    if SetProcessWorkingSetSizeEx(handle, usize::MAX, usize::MAX, 0) != 0 {
                        trimmed += 1;
                    }
                    CloseHandle(handle);
                }
            }
        }
        trimmed
    }

    pub fn purge_standby_list() -> bool {
        if !crate::elevation::is_elevated() {
            return false;
        }
        let _ = enable_privilege("SeProfileSingleProcessPrivilege");
        let _ = enable_privilege("SeIncreaseQuotaPrivilege");

        unsafe {
            let ntdll = GetModuleHandleW(wide_str("ntdll.dll").as_ptr());
            if ntdll.is_null() {
                return false;
            }
            let sym = GetProcAddress(ntdll, b"NtSetSystemInformation\0".as_ptr());
            if sym.is_null() {
                return false;
            }
            type NtSetSystemInfoFn = unsafe extern "system" fn(u32, *mut c_void, u32) -> i32;
            let func: NtSetSystemInfoFn = std::mem::transmute(sym);

            let mut flush_cmd = MEMORY_FLUSH_MODIFIED_LIST;
            let _ = func(
                SYSTEM_MEMORY_LIST_INFORMATION,
                (&mut flush_cmd as *mut i32).cast::<c_void>(),
                std::mem::size_of::<i32>() as u32,
            );
            let mut purge_cmd = MEMORY_PURGE_STANDBY_LIST;
            let status = func(
                SYSTEM_MEMORY_LIST_INFORMATION,
                (&mut purge_cmd as *mut i32).cast::<c_void>(),
                std::mem::size_of::<i32>() as u32,
            );
            status == 0
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct FileTime {
        dw_low: u32,
        dw_high: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct RmUniqueProcess {
        dw_process_id: u32,
        process_start_time: FileTime,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RmProcessInfo {
        process: RmUniqueProcess,
        str_app_name: [u16; 256],
        str_service_short_name: [u16; 64],
        application_type: u32,
        app_status: u32,
        ts_session_id: u32,
        b_restartable: i32,
    }

    impl Default for RmProcessInfo {
        fn default() -> Self {
            Self {
                process: RmUniqueProcess::default(),
                str_app_name: [0; 256],
                str_service_short_name: [0; 64],
                application_type: 0,
                app_status: 0,
                ts_session_id: 0,
                b_restartable: 0,
            }
        }
    }

    fn from_wide_buf(buf: &[u16]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len]).trim().to_string()
    }

    fn rm_app_type_label(code: u32) -> &'static str {
        match code {
            0 => "unknown",
            1 => "main-window",
            2 => "other-window",
            3 => "service",
            4 => "explorer",
            5 => "console",
            1000 => "critical",
            _ => "other",
        }
    }

    pub fn find_locks(target_path: &Path) -> Result<Vec<LockingProcess>, String> {
        let wide_path: Vec<u16> = target_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let lib = LoadLibraryW(wide_str("rstrtmgr.dll").as_ptr());
            if lib.is_null() {
                return Err("rstrtmgr-unavailable".into());
            }

            type RmStartFn = unsafe extern "system" fn(*mut u32, u32, *mut u16) -> u32;
            type RmRegisterFn = unsafe extern "system" fn(
                u32,
                u32,
                *const *const u16,
                u32,
                *const RmUniqueProcess,
                u32,
                *const *const u16,
            ) -> u32;
            type RmGetListFn = unsafe extern "system" fn(
                u32,
                *mut u32,
                *mut u32,
                *mut RmProcessInfo,
                *mut u32,
            ) -> u32;
            type RmEndFn = unsafe extern "system" fn(u32) -> u32;

            let p_start = GetProcAddress(lib, b"RmStartSession\0".as_ptr());
            let p_reg = GetProcAddress(lib, b"RmRegisterResources\0".as_ptr());
            let p_list = GetProcAddress(lib, b"RmGetList\0".as_ptr());
            let p_end = GetProcAddress(lib, b"RmEndSession\0".as_ptr());

            if p_start.is_null() || p_reg.is_null() || p_list.is_null() || p_end.is_null() {
                FreeLibrary(lib);
                return Err("rstrtmgr-symbols-missing".into());
            }

            let rm_start: RmStartFn = std::mem::transmute(p_start);
            let rm_register: RmRegisterFn = std::mem::transmute(p_reg);
            let rm_get_list: RmGetListFn = std::mem::transmute(p_list);
            let rm_end: RmEndFn = std::mem::transmute(p_end);

            let mut session: u32 = 0;
            let mut key_buf = [0u16; 64];
            let rc = rm_start(&mut session, 0, key_buf.as_mut_ptr());
            if rc != 0 {
                FreeLibrary(lib);
                return Err(format!("rm-start-failed:{rc}"));
            }

            let file_ptr = wide_path.as_ptr();
            let reg_rc = rm_register(
                session,
                1,
                &file_ptr,
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
            );
            if reg_rc != 0 {
                rm_end(session);
                FreeLibrary(lib);
                return Err(format!("rm-register-failed:{reg_rc}"));
            }

            let mut needed: u32 = 0;
            let mut count: u32 = 0;
            let mut reboot_reasons: u32 = 0;
            let first_rc = rm_get_list(
                session,
                &mut needed,
                &mut count,
                std::ptr::null_mut(),
                &mut reboot_reasons,
            );

            let mut out = Vec::new();
            const ERROR_MORE_DATA: u32 = 234;
            if first_rc == ERROR_MORE_DATA && needed > 0 {
                let mut infos = vec![RmProcessInfo::default(); needed as usize];
                count = needed;
                let second_rc = rm_get_list(
                    session,
                    &mut needed,
                    &mut count,
                    infos.as_mut_ptr(),
                    &mut reboot_reasons,
                );
                if second_rc == 0 {
                    for info in infos.into_iter().take(count as usize) {
                        let name = from_wide_buf(&info.str_app_name);
                        let fallback = from_wide_buf(&info.str_service_short_name);
                        out.push(LockingProcess {
                            pid: info.process.dw_process_id,
                            name: if !name.is_empty() { name } else { fallback },
                            app_type: rm_app_type_label(info.application_type).to_string(),
                            restartable: info.b_restartable != 0,
                        });
                    }
                }
            }

            rm_end(session);
            FreeLibrary(lib);
            Ok(out)
        }
    }
}

pub fn reduce_memory(purge_standby: bool) -> Result<MemoryTrimResult, String> {
    let before = query_memory_stats();
    let elevated = crate::elevation::is_elevated();

    #[cfg(windows)]
    let (trimmed_processes, standby_purged) = {
        let trimmed = win_mem::trim_working_sets();
        let purged = if purge_standby {
            win_mem::purge_standby_list()
        } else {
            false
        };
        std::thread::sleep(std::time::Duration::from_millis(150));
        (trimmed, purged)
    };

    #[cfg(not(windows))]
    let (trimmed_processes, standby_purged) = {
        let _ = purge_standby;
        (0u32, false)
    };

    let after = query_memory_stats();
    let freed_bytes = before.used_phys_bytes.saturating_sub(after.used_phys_bytes);
    Ok(MemoryTrimResult {
        before_used_bytes: before.used_phys_bytes,
        after_used_bytes: after.used_phys_bytes,
        freed_bytes,
        trimmed_processes,
        standby_purged,
        elevated,
    })
}

pub fn list_top_processes(limit: usize) -> Vec<ProcessEntry> {
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_memory()
            .with_cpu()
            .with_exe(UpdateKind::OnlyIfNotSet),
    );
    let mut rows: Vec<ProcessEntry> = sys
        .processes()
        .iter()
        .map(|(pid, p)| {
            let name = p.name().to_string_lossy().into_owned();
            let exe_path = p
                .exe()
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_default();
            let raw_pid = pid.as_u32();
            ProcessEntry {
                pid: raw_pid,
                protected_system: raw_pid <= 4 || raw_pid == std::process::id() || is_protected_process_name(&name),
                name,
                exe_path,
                memory_bytes: p.memory(),
                cpu_pct: (p.cpu_usage() * 10.0).round() / 10.0,
            }
        })
        .collect();
    rows.sort_by(|a, b| b.memory_bytes.cmp(&a.memory_bytes).then_with(|| a.pid.cmp(&b.pid)));
    rows.truncate(limit.clamp(5, 100));
    rows
}

pub fn terminate_user_process(pid: u32) -> Result<(), String> {
    if pid <= 4 || pid == std::process::id() {
        return Err("protected-process".into());
    }
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing(),
    );
    let target = sysinfo::Pid::from_u32(pid);
    let Some(proc_info) = sys.process(target) else {
        return Err("process-not-found".into());
    };
    let name = proc_info.name().to_string_lossy();
    if is_protected_process_name(&name) {
        return Err("protected-process".into());
    }
    if proc_info.kill() {
        Ok(())
    } else {
        Err("terminate-failed".into())
    }
}

pub fn find_locking_processes(target_path: &Path) -> Result<Vec<LockingProcess>, String> {
    if !target_path.exists() {
        return Err("path-not-found".into());
    }
    #[cfg(windows)]
    {
        win_mem::find_locks(target_path)
    }
    #[cfg(not(windows))]
    {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_stats_percentage_is_computed_cleanly() {
        let s = build_memory_stats(16_000_000_000, 4_000_000_000, 12_000_000_000, 20_000_000_000);
        assert_eq!(s.used_phys_bytes, 12_000_000_000);
        assert_eq!(s.used_pct, 75.0);
        let zero = build_memory_stats(0, 0, 0, 0);
        assert_eq!(zero.used_pct, 0.0);
    }

    #[test]
    fn protected_process_list_guards_core_windows_daemons() {
        assert!(is_protected_process_name("csrss.exe"));
        assert!(is_protected_process_name("LSASS.EXE"));
        assert!(is_protected_process_name("dwm.exe"));
        assert!(is_protected_process_name("SLClean.exe"));
        assert!(!is_protected_process_name("notepad.exe"));
        assert!(!is_protected_process_name("chrome.exe"));
    }

    #[test]
    fn top_processes_are_sorted_descending_by_memory() {
        let list = list_top_processes(10);
        assert!(list.len() <= 10);
        assert!(list.windows(2).all(|w| w[0].memory_bytes >= w[1].memory_bytes));
    }

    #[test]
    fn refuses_terminating_self_or_kernel_pid() {
        assert_eq!(terminate_user_process(0).unwrap_err(), "protected-process");
        assert_eq!(terminate_user_process(4).unwrap_err(), "protected-process");
        assert_eq!(terminate_user_process(std::process::id()).unwrap_err(), "protected-process");
    }
}
