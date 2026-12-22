//! Liệt kê một thư mục kèm dung lượng thật trên đĩa của từng file. Độ dài file (`len`) không nói
//! lên chỗ trống sẽ lấy lại được: file nén, file thưa và file đám mây của OneDrive chiếm ít hơn,
//! file nhỏ chiếm tròn cluster. Trên Windows một lần gọi `FileIdBothDirectoryInfo` trả luôn dung
//! lượng cấp phát, thời gian và mã file cho cả loạt mục, nên không phải mở từng file.

use std::ffi::OsString;
use std::io;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct DiskEntry {
    pub name: OsString,
    pub is_dir: bool,
    /// Symlink hoặc junction: không đi theo và không tính dung lượng của đích.
    pub is_link: bool,
    /// Byte thật sự chiếm trên đĩa.
    pub allocated: u64,
    /// Giây epoch, 0 khi không biết.
    pub created: u64,
    pub modified: u64,
    /// Mã file trong ổ đĩa; các hardlink của cùng một file có cùng mã. 0 khi không biết.
    pub file_id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileFacts {
    pub allocated: u64,
    /// Số tên (hardlink) đang trỏ tới file này.
    pub links: u32,
}

impl FileFacts {
    /// Ổ chỉ trống thêm khi tên cuối cùng của file mất đi.
    pub fn freed(&self) -> u64 {
        if self.links > 1 { 0 } else { self.allocated }
    }
}

impl DiskEntry {
    /// Thời điểm muộn nhất giữa lúc tạo và lúc sửa. File vừa giải nén giữ ngày sửa cũ của gói,
    /// chỉ ngày tạo mới cho biết nó vừa xuất hiện.
    pub fn touched(&self) -> u64 {
        self.created.max(self.modified)
    }
}

#[cfg(windows)]
pub use win::{delete_file, file_facts, list, long_path};

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Component, Prefix};
    use std::sync::OnceLock;

    type Handle = isize;
    const INVALID: Handle = -1;
    const FILE_LIST_DIRECTORY: u32 = 0x1;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const DELETE: u32 = 0x0001_0000;
    const SHARE_ALL: u32 = 0x7;
    const OPEN_EXISTING: u32 = 3;
    const FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const CLASS_STANDARD_INFO: u32 = 1;
    const CLASS_DISPOSITION_EX: u32 = 21;
    /// DELETE | POSIX_SEMANTICS (tên biến mất ngay) | IGNORE_READONLY_ATTRIBUTE.
    const DISPOSE_NOW: u32 = 0x1 | 0x2 | 0x10;
    const CLASS_ID_BOTH_DIR: u32 = 10;
    const CLASS_ID_BOTH_DIR_RESTART: u32 = 11;
    const ERROR_NO_MORE_FILES: i32 = 18;
    const ATTR_DIRECTORY: u32 = 0x10;
    const ATTR_REPARSE: u32 = 0x400;
    /// Bit "name surrogate" của reparse tag: symlink, junction. Các tag khác (OneDrive, nén WOF)
    /// vẫn là file thật.
    const TAG_NAME_SURROGATE: u32 = 0x2000_0000;

    extern "system" {
        fn CreateFileW(name: *const u16, access: u32, share: u32, sec: *const c_void, disp: u32, flags: u32, tmpl: Handle) -> Handle;
        fn GetFileInformationByHandleEx(h: Handle, class: u32, buf: *mut c_void, size: u32) -> i32;
        fn SetFileInformationByHandle(h: Handle, class: u32, buf: *const c_void, size: u32) -> i32;
        fn GetLongPathNameW(short: *const u16, long: *mut u16, len: u32) -> u32;
        fn GetModuleHandleW(name: *const u16) -> isize;
        fn GetProcAddress(module: isize, name: *const u8) -> *const c_void;
        fn CloseHandle(h: Handle) -> i32;
    }

    /// Dạng đầy đủ của đường dẫn viết tắt kiểu `C:\Users\NGUYEN~1`. Windows hay đặt `%TEMP%` như
    /// vậy khi tên người dùng dài hoặc có dấu cách, làm mọi phép so đường dẫn trượt. Không đổi được
    /// thì trả nguyên.
    pub fn long_path(path: &Path) -> std::path::PathBuf {
        let short: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut buf = vec![0u16; 1024];
        // SAFETY: `short` kết thúc bằng 0; vùng đệm thuộc về ta và đúng độ dài đã báo.
        let n = unsafe { GetLongPathNameW(short.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if n == 0 || n >= buf.len() {
            return path.to_path_buf();
        }
        OsString::from_wide(&buf[..n]).into()
    }

    type InfoByName = unsafe extern "system" fn(*const u16, u32, *mut c_void, u32) -> i32;
    const CLASS_STAT_BASIC_BY_NAME: u32 = 3;

    /// `GetFileInformationByName` hỏi thông tin file mà không phải mở file, nhanh hơn khoảng bốn
    /// lần. Chỉ Windows 11 đời mới có, nên phải dò lúc chạy.
    fn info_by_name() -> Option<InfoByName> {
        static FOUND: OnceLock<Option<InfoByName>> = OnceLock::new();
        *FOUND.get_or_init(|| {
            let dll: Vec<u16> = "kernelbase.dll\0".encode_utf16().collect();
            // SAFETY: hai chuỗi đều kết thúc bằng 0; kernelbase luôn được nạp sẵn và không bị gỡ;
            // kiểu hàm đúng với khai báo của Windows SDK.
            unsafe {
                let module = GetModuleHandleW(dll.as_ptr());
                let f = if module == 0 { std::ptr::null() } else { GetProcAddress(module, c"GetFileInformationByName".as_ptr().cast()) };
                (!f.is_null()).then(|| std::mem::transmute::<*const c_void, InfoByName>(f))
            }
        })
    }

    fn facts_by_name(path: &Path) -> Option<FileFacts> {
        let query = info_by_name()?;
        // FILE_STAT_BASIC_INFORMATION: AllocationSize ở byte 40, FileAttributes 56, NumberOfLinks 64.
        let mut buf = [0u64; 16];
        // SAFETY: `wide` kết thúc bằng 0; vùng đệm thuộc về ta và đúng kích thước đã báo.
        let ok = unsafe { query(wide(path).as_ptr(), CLASS_STAT_BASIC_BY_NAME, buf.as_mut_ptr().cast(), 128) };
        let is_reparse = buf[7] as u32 & ATTR_REPARSE != 0;
        (ok != 0 && !is_reparse).then(|| FileFacts { allocated: buf[5], links: buf[8] as u32 })
    }

    struct Owned(Handle);
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: handle mở thành công trong `open`, chỉ đóng một lần tại đây.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// Đường dẫn UTF-16 kết thúc bằng 0, thêm tiền tố `\\?\` để không vướng giới hạn 260 ký tự
    /// (`node_modules` lồng nhau thường vượt). Đường dẫn có `.`/`..` thì giữ nguyên.
    fn wide(path: &Path) -> Vec<u16> {
        let plain_disk = matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
            && path.is_absolute()
            && !path.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir));
        let mut out: Vec<u16> = Vec::new();
        if plain_disk {
            out.extend(r"\\?\".encode_utf16());
        }
        out.extend(path.as_os_str().encode_wide().map(|c| if c == b'/' as u16 { b'\\' as u16 } else { c }));
        out.push(0);
        out
    }

    fn open(path: &Path, access: u32, flags: u32) -> io::Result<Owned> {
        let name = wide(path);
        // SAFETY: `name` là chuỗi UTF-16 kết thúc bằng 0 và sống suốt lời gọi.
        let h = unsafe { CreateFileW(name.as_ptr(), access, SHARE_ALL, std::ptr::null(), OPEN_EXISTING, flags, 0) };
        if h == INVALID {
            Err(io::Error::last_os_error())
        } else {
            Ok(Owned(h))
        }
    }

    fn epoch(filetime: u64) -> u64 {
        (filetime / 10_000_000).saturating_sub(11_644_473_600)
    }

    fn u32_at(b: &[u8], i: usize) -> u32 {
        u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
    }

    fn u64_at(b: &[u8], i: usize) -> u64 {
        u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
    }

    /// Phần cố định của FILE_ID_BOTH_DIR_INFO; tên file nằm ngay sau.
    const HEADER: usize = 104;

    pub fn list(dir: &Path) -> io::Result<Vec<DiskEntry>> {
        let h = open(dir, FILE_LIST_DIRECTORY, FLAG_BACKUP_SEMANTICS)?;
        let mut out = Vec::new();
        // u64 để vùng đệm canh đúng 8 byte như cấu trúc của Windows đòi hỏi.
        let mut buf = vec![0u64; 8 * 1024];
        let size = buf.len() * 8;
        let mut class = CLASS_ID_BOTH_DIR_RESTART;
        loop {
            // SAFETY: vùng đệm thuộc về ta, đúng kích thước đã báo; handle còn mở.
            let ok = unsafe { GetFileInformationByHandleEx(h.0, class, buf.as_mut_ptr().cast(), size as u32) };
            if ok == 0 {
                let e = io::Error::last_os_error();
                return if e.raw_os_error() == Some(ERROR_NO_MORE_FILES) { Ok(out) } else { Err(e) };
            }
            class = CLASS_ID_BOTH_DIR;
            // SAFETY: đọc lại chính vùng đệm vừa được ghi dưới dạng byte.
            let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), size) };
            let mut at = 0usize;
            while at + HEADER <= bytes.len() {
                let rec = &bytes[at..];
                let next = u32_at(rec, 0) as usize;
                let name_len = u32_at(rec, 60) as usize;
                if HEADER + name_len > rec.len() {
                    break;
                }
                let name: Vec<u16> = rec[HEADER..HEADER + name_len].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                let dot = name == [b'.' as u16] || name == [b'.' as u16, b'.' as u16];
                if !dot {
                    let attr = u32_at(rec, 56);
                    // Với reparse point, ô EaSize mang reparse tag.
                    let is_link = attr & ATTR_REPARSE != 0 && u32_at(rec, 64) & TAG_NAME_SURROGATE != 0;
                    let is_dir = attr & ATTR_DIRECTORY != 0;
                    let name = OsString::from_wide(&name);
                    let mut allocated = if is_dir { 0 } else { u64_at(rec, 48) };
                    // File được Windows nén ngầm có dữ liệu nhưng danh sách thư mục ghi 0 byte cấp
                    // phát; con số thật chỉ có khi hỏi thẳng file.
                    if !is_dir && allocated == 0 && u64_at(rec, 40) > 0 {
                        allocated = file_facts(&dir.join(&name)).map_or(0, |f| f.allocated);
                    }
                    out.push(DiskEntry {
                        name,
                        is_dir,
                        is_link,
                        allocated,
                        created: epoch(u64_at(rec, 8)),
                        modified: epoch(u64_at(rec, 24)),
                        file_id: u64_at(rec, 96),
                    });
                }
                if next == 0 {
                    break;
                }
                at += next;
            }
        }
    }

    /// Dung lượng và số hardlink của một file. Tốn một lời gọi cho từng file nên chỉ dùng khi cần.
    pub fn file_facts(path: &Path) -> Option<FileFacts> {
        facts_by_name(path).or_else(|| facts_by_handle(path))
    }

    pub(super) fn facts_by_handle(path: &Path) -> Option<FileFacts> {
        facts(&open(path, FILE_READ_ATTRIBUTES, FLAG_BACKUP_SEMANTICS | FLAG_OPEN_REPARSE_POINT).ok()?)
    }

    /// Xoá một file và trả dung lượng, số hardlink của nó ngay trước khi xoá. Mở file một lần thay
    /// vì ba (hỏi loại, hỏi dung lượng, xoá). Không mở được thư mục vì thiếu BACKUP_SEMANTICS.
    pub fn delete_file(path: &Path) -> Option<FileFacts> {
        let h = open(path, DELETE | FILE_READ_ATTRIBUTES, FLAG_OPEN_REPARSE_POINT).ok()?;
        let facts = facts(&h)?;
        // SAFETY: FILE_DISPOSITION_INFO_EX là một u32 cờ; handle còn mở.
        let ok = unsafe { SetFileInformationByHandle(h.0, CLASS_DISPOSITION_EX, std::ptr::from_ref(&DISPOSE_NOW).cast(), 4) };
        (ok != 0).then_some(facts)
    }

    fn facts(h: &Owned) -> Option<FileFacts> {
        // FILE_STANDARD_INFO: AllocationSize, EndOfFile, NumberOfLinks, DeletePending, Directory.
        let mut buf = [0u64; 3];
        // SAFETY: vùng đệm 24 byte đúng bằng FILE_STANDARD_INFO.
        let ok = unsafe { GetFileInformationByHandleEx(h.0, CLASS_STANDARD_INFO, buf.as_mut_ptr().cast(), 24) };
        (ok != 0).then(|| FileFacts { allocated: buf[0], links: buf[2] as u32 })
    }
}

#[cfg(not(windows))]
pub fn long_path(path: &Path) -> std::path::PathBuf {
    path.to_path_buf()
}

#[cfg(not(windows))]
pub fn delete_file(path: &Path) -> Option<FileFacts> {
    let facts = file_facts(path)?;
    std::fs::remove_file(path).ok().map(|_| facts)
}

#[cfg(not(windows))]
pub fn list(dir: &Path) -> io::Result<Vec<DiskEntry>> {
    use std::os::unix::fs::MetadataExt;
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir)?.flatten() {
        let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
        out.push(DiskEntry {
            name: e.file_name(),
            is_dir: m.is_dir(),
            is_link: m.file_type().is_symlink(),
            allocated: if m.is_dir() { 0 } else { m.blocks() * 512 },
            created: m.ctime().max(0) as u64,
            modified: m.mtime().max(0) as u64,
            file_id: m.ino(),
        });
    }
    Ok(out)
}

#[cfg(not(windows))]
pub fn file_facts(path: &Path) -> Option<FileFacts> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::symlink_metadata(path).ok()?;
    Some(FileFacts { allocated: m.blocks() * 512, links: m.nlink() as u32 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// Tên tắt đổi được sang tên đầy đủ; đường dẫn không tồn tại thì trả nguyên.
    #[cfg(windows)]
    #[test]
    fn short_names_become_full_paths() {
        if Path::new(r"C:\PROGRA~1").exists() {
            assert_eq!(long_path(Path::new(r"C:\PROGRA~1")), Path::new(r"C:\Program Files"));
        }
        let missing = Path::new(r"C:\slclean-no-such-folder-8841");
        assert_eq!(long_path(missing), missing);
    }

    #[test]
    fn lists_names_sizes_and_shared_file_ids() {
        let d = std::env::temp_dir().join(format!("slclean-entries-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("thư mục")).unwrap();
        fs::write(d.join("a.bin"), vec![7u8; 65_536]).unwrap();
        fs::hard_link(d.join("a.bin"), d.join("b.bin")).unwrap();
        for i in 0..900 {
            fs::write(d.join(format!("many-files-with-a-longer-name-{i}")), b"").unwrap();
        }
        let got = list(&d).unwrap();
        assert_eq!(got.len(), 903, "every batch must be read");
        let find = |n: &str| got.iter().find(|e| e.name == n).unwrap();
        assert!(find("thư mục").is_dir);
        assert_eq!(find("a.bin").allocated, 65_536);
        assert_eq!(find("a.bin").file_id, find("b.bin").file_id);
        assert!(find("a.bin").touched() > 1_600_000_000);
        assert_eq!(file_facts(&d.join("a.bin")), Some(FileFacts { allocated: 65_536, links: 2 }));
        #[cfg(windows)]
        assert_eq!(win::facts_by_handle(&d.join("a.bin")), file_facts(&d.join("a.bin")), "both ways must agree");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn missing_folder_is_an_error() {
        assert!(list(&std::env::temp_dir().join("slclean-no-such-folder-8841")).is_err());
    }
}
