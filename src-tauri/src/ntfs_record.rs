//! Đọc một bản ghi của bảng file NTFS ($MFT). Chỉ là phép đọc byte, không đụng tới ổ đĩa, nên thử
//! được bằng dữ liệu dựng tay. Bản ghi hỏng hoặc lạ thì bỏ qua, không bao giờ panic.

pub const ROOT: u32 = 5;
/// Số bản ghi đầu dành cho file hệ thống của NTFS; Windows không cho thấy chúng khi liệt kê.
pub const RESERVED: u32 = 24;

const STANDARD_INFORMATION: u32 = 0x10;
const ATTRIBUTE_LIST: u32 = 0x20;
const FILE_NAME: u32 = 0x30;
const DATA: u32 = 0x80;
const BITMAP: u32 = 0xB0;
const REPARSE_POINT: u32 = 0xC0;
const END: u32 = 0xFFFF_FFFF;
const DOS_ONLY: u8 = 2;
const COMPRESSED_OR_SPARSE: u16 = 0x8001;

pub fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

pub fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

pub fn u64_at(b: &[u8], i: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(i..i + 8)?.try_into().ok()?))
}

/// Mã file 64 bit gồm số bản ghi (48 bit thấp) và số lần bản ghi được dùng lại.
pub fn split_ref(r: u64) -> (u32, u16) {
    ((r & 0xFFFF_FFFF) as u32, (r >> 48) as u16)
}

/// Một đoạn liên tục trên đĩa; `lcn` là None với đoạn thưa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub lcn: Option<u64>,
    pub clusters: u64,
}

pub fn runs(mut b: &[u8]) -> Vec<Run> {
    let mut out = Vec::new();
    let mut lcn = 0i64;
    while let Some(&head) = b.first() {
        let (len, off) = ((head & 15) as usize, (head >> 4) as usize);
        if head == 0 || len == 0 || len > 8 || off > 8 || b.len() < 1 + len + off {
            break;
        }
        let mut clusters = 0u64;
        for (i, v) in b[1..1 + len].iter().enumerate() {
            clusters |= (*v as u64) << (8 * i);
        }
        let at = &b[1 + len..1 + len + off];
        let mut delta = if at.last().is_some_and(|v| v & 0x80 != 0) { -1i64 } else { 0 };
        for v in at.iter().rev() {
            delta = (delta << 8) | *v as i64;
        }
        lcn = lcn.wrapping_add(delta);
        out.push(Run { lcn: (off > 0).then_some(lcn as u64), clusters });
        b = &b[1 + len + off..];
    }
    out
}

/// Một thuộc tính trong bản ghi, đã cắt đúng phạm vi.
pub struct Attribute<'a> {
    pub kind: u32,
    raw: &'a [u8],
}

impl<'a> Attribute<'a> {
    fn non_resident(&self) -> bool {
        self.raw[8] != 0
    }

    fn named(&self) -> bool {
        self.raw[9] != 0
    }

    fn name_is(&self, name: &str) -> bool {
        let Some(at) = u16_at(self.raw, 10).map(usize::from) else { return false };
        let Some(raw) = self.raw.get(at..at + 2 * self.raw[9] as usize) else { return false };
        raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).eq(name.encode_utf16())
    }

    pub fn value(&self) -> Option<&'a [u8]> {
        if self.non_resident() {
            return None;
        }
        let at = u16_at(self.raw, 20)? as usize;
        self.raw.get(at..at + u32_at(self.raw, 16)? as usize)
    }

    pub fn first_vcn(&self) -> u64 {
        if self.non_resident() { u64_at(self.raw, 16).unwrap_or(0) } else { 0 }
    }

    pub fn runs(&self) -> Vec<Run> {
        let at = u16_at(self.raw, 32).unwrap_or(0) as usize;
        if self.non_resident() { self.raw.get(at..).map(runs).unwrap_or_default() } else { Vec::new() }
    }

    /// Độ dài phần đã ghi của một luồng dữ liệu.
    pub fn valid_len(&self) -> Option<u64> {
        if self.non_resident() { u64_at(self.raw, 56) } else { u32_at(self.raw, 16).map(u64::from) }
    }

    /// Số byte chiếm trên đĩa, cùng cách tính với danh sách thư mục của Windows.
    fn allocated(&self) -> Option<u64> {
        if !self.non_resident() {
            return Some((u32_at(self.raw, 16)? as u64 + 7) & !7);
        }
        let packed = u16_at(self.raw, 12)? & COMPRESSED_OR_SPARSE != 0;
        u64_at(self.raw, if packed { 64 } else { 40 })
    }
}

pub fn attributes(record: &[u8]) -> impl Iterator<Item = Attribute<'_>> {
    let mut at = u16_at(record, 20).unwrap_or(u16::MAX) as usize;
    std::iter::from_fn(move || {
        let kind = u32_at(record, at)?;
        let len = u32_at(record, at + 4)? as usize;
        if kind == END || len < 24 {
            return None;
        }
        let raw = record.get(at..at + len)?;
        at += len;
        Some(Attribute { kind, raw })
    })
}

/// Hai byte cuối mỗi khối 512 byte được NTFS thay bằng số kiểm tra; trả chúng về chỗ cũ. False
/// khi bản ghi không hợp lệ hoặc đang ghi dở.
pub fn repair(record: &mut [u8]) -> bool {
    if record.get(..4) != Some(b"FILE") {
        return false;
    }
    let (Some(at), Some(count)) = (u16_at(record, 4), u16_at(record, 6)) else { return false };
    let at = at as usize;
    let Some(check) = u16_at(record, at) else { return false };
    if (count as usize) < record.len() / 512 + 1 {
        return false;
    }
    for i in 1..=record.len() / 512 {
        let end = i * 512 - 2;
        let Some(original) = u16_at(record, at + 2 * i) else { return false };
        if u16_at(record, end) != Some(check) {
            return false;
        }
        record[end..end + 2].copy_from_slice(&original.to_le_bytes());
    }
    true
}

/// Phần một bản ghi cho biết về file chủ của nó. File lớn trải ra nhiều bản ghi; các phần được
/// gộp theo `owner`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Piece {
    pub owner: u32,
    /// Bản ghi phụ, chỉ bổ sung cho `owner`.
    pub extra: bool,
    pub seq: u16,
    pub is_dir: bool,
    /// Thời điểm tạo và sửa, FILETIME.
    pub times: Option<(u64, u64)>,
    pub allocated: Option<u64>,
    /// Dung lượng khi Windows nén ngầm file (WOF): dữ liệu thật nằm ở luồng riêng.
    pub packed: Option<u64>,
    pub reparse_tag: Option<u32>,
    /// Cluster chứa loại reparse khi nó không nằm gọn trong bản ghi (thư mục của OneDrive).
    pub reparse_at: Option<u64>,
}

/// Đọc một bản ghi đã `repair`. `on_name` nhận từng tên thật (hardlink) và thư mục cha của nó.
pub fn read(record: &[u8], number: u32, mut on_name: impl FnMut(u64, &[u8])) -> Option<Piece> {
    let flags = u16_at(record, 22)?;
    if flags & 1 == 0 {
        return None;
    }
    let base = u64_at(record, 32)?;
    let seq = u16_at(record, 16)?;
    let (owner, owner_seq) = if base == 0 { (number, seq) } else { split_ref(base) };
    let mut p = Piece { owner, extra: base != 0, seq: owner_seq, is_dir: flags & 2 != 0, ..Piece::default() };
    for a in attributes(record) {
        match a.kind {
            STANDARD_INFORMATION => p.times = a.value().and_then(|v| Some((u64_at(v, 0)?, u64_at(v, 8)?))),
            FILE_NAME => {
                let Some(v) = a.value().filter(|v| v.len() >= 66 && v[65] != DOS_ONLY) else { continue };
                if let (Some(parent), Some(name)) = (u64_at(v, 0), v.get(66..66 + 2 * v[64] as usize)) {
                    on_name(parent, name);
                }
            }
            DATA if a.first_vcn() == 0 && !a.named() => p.allocated = a.allocated(),
            DATA if a.first_vcn() == 0 && a.name_is("WofCompressedData") => p.packed = a.allocated(),
            // Không rõ loại thì coi như liên kết: thà bỏ sót còn hơn đi lạc sang chỗ khác.
            REPARSE_POINT if a.non_resident() => {
                p.reparse_tag = Some(u32::MAX);
                p.reparse_at = a.runs().first().and_then(|r| r.lcn);
            }
            REPARSE_POINT => p.reparse_tag = a.value().and_then(|v| u32_at(v, 0)).or(Some(u32::MAX)),
            _ => {}
        }
    }
    Some(p)
}

/// Luồng dữ liệu không tên có trong bản ghi (dùng để tìm chính $MFT).
pub fn main_data(record: &[u8]) -> Option<Attribute<'_>> {
    attributes(record).find(|a| a.kind == DATA && !a.named())
}

/// Mỗi bit cho biết một bản ghi của $MFT có đang dùng không.
pub fn in_use_bitmap(record: &[u8]) -> Option<Attribute<'_>> {
    attributes(record).find(|a| a.kind == BITMAP && !a.named())
}

pub fn attribute_list(record: &[u8]) -> Option<Attribute<'_>> {
    attributes(record).find(|a| a.kind == ATTRIBUTE_LIST)
}

/// Các bản ghi phụ giữ phần còn lại của luồng dữ liệu không tên.
pub fn data_holders(list: &[u8]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut at = 0;
    while let (Some(kind), Some(len)) = (u32_at(list, at), u16_at(list, at + 4)) {
        if len < 24 {
            break;
        }
        if kind == DATA && list.get(at + 6) == Some(&0) {
            out.extend(u64_at(list, at + 16).map(|r| split_ref(r).0));
        }
        at += len as usize;
    }
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resident(kind: u32, value: &[u8]) -> Vec<u8> {
        let len = (24 + value.len() + 7) & !7;
        let mut a = vec![0u8; len];
        a[..4].copy_from_slice(&kind.to_le_bytes());
        a[4..8].copy_from_slice(&(len as u32).to_le_bytes());
        a[16..20].copy_from_slice(&(value.len() as u32).to_le_bytes());
        a[20] = 24;
        a[24..24 + value.len()].copy_from_slice(value);
        a
    }

    fn file_name(parent: u64, name: &str, space: u8) -> Vec<u8> {
        let mut v = vec![0u8; 66];
        v[..8].copy_from_slice(&parent.to_le_bytes());
        v[64] = name.encode_utf16().count() as u8;
        v[65] = space;
        v.extend(name.encode_utf16().flat_map(u16::to_le_bytes));
        resident(FILE_NAME, &v)
    }

    /// Bản ghi 1024 byte đã được thay byte cuối mỗi khối như NTFS ghi ra đĩa.
    fn record(flags: u16, base: u64, attrs: &[Vec<u8>]) -> Vec<u8> {
        let mut r = vec![0u8; 1024];
        r[..4].copy_from_slice(b"FILE");
        r[4] = 48;
        r[6] = 3;
        r[16] = 7;
        r[20] = 56;
        r[22..24].copy_from_slice(&flags.to_le_bytes());
        r[32..40].copy_from_slice(&base.to_le_bytes());
        let body: Vec<u8> = attrs.iter().flatten().copied().chain([0xFF; 4]).collect();
        r[56..56 + body.len()].copy_from_slice(&body);
        r[48..50].copy_from_slice(&[0xAB, 0xCD]);
        for i in 1..=2 {
            let end = i * 512 - 2;
            let (a, b) = (r[end], r[end + 1]);
            r[48 + 2 * i] = a;
            r[49 + 2 * i] = b;
            r[end..end + 2].copy_from_slice(&[0xAB, 0xCD]);
        }
        r
    }

    #[test]
    fn reads_names_links_and_size() {
        let mut data = vec![0u8; 72];
        data[..4].copy_from_slice(&DATA.to_le_bytes());
        data[4] = 72;
        data[8] = 1;
        data[41] = 0x20;
        let long_name = "x".repeat(200);
        let mut r = record(1, 0, &[file_name(5, "THU~1", DOS_ONLY), file_name(5, "thư mục", 1), file_name(9, &long_name, 0), data]);
        assert!(repair(&mut r));
        let mut names = Vec::new();
        let p = read(&r, 40, |parent, n| names.push((parent, n.len() / 2))).unwrap();
        assert_eq!(names, [(5, 7), (9, 200)], "the 8.3 alias is not a hard link");
        assert_eq!((p.owner, p.seq, p.allocated, p.is_dir), (40, 7, Some(0x2000), false));
    }

    #[test]
    fn skips_free_torn_and_foreign_records() {
        let mut free = record(0, 0, &[]);
        assert!(repair(&mut free));
        assert!(read(&free, 1, |_, _| {}).is_none());
        let mut torn = record(1, 0, &[]);
        torn[1022] ^= 1;
        assert!(!repair(&mut torn));
        assert!(!repair(&mut [0u8; 1024]));
    }

    #[test]
    fn extra_records_point_to_their_owner() {
        let mut r = record(1, (3u64 << 48) | 99, &[file_name(5, "b", 0)]);
        assert!(repair(&mut r));
        let p = read(&r, 40, |_, _| {}).unwrap();
        assert_eq!((p.owner, p.seq, p.extra), (99, 3, true));
    }

    #[test]
    fn small_files_round_up_like_windows_does() {
        let mut r = record(1, 0, &[resident(DATA, b"x")]);
        repair(&mut r);
        assert_eq!(read(&r, 40, |_, _| {}).unwrap().allocated, Some(8));
    }

    #[test]
    fn runs_follow_signed_offsets_and_holes() {
        // 0x18 cluster tại 0x5634, rồi 0x10 cluster lùi lại 0x10, rồi một lỗ 4 cluster.
        let got = runs(&[0x21, 0x18, 0x34, 0x56, 0x11, 0x10, 0xF0, 0x01, 0x04, 0x00]);
        assert_eq!(got, [Run { lcn: Some(0x5634), clusters: 0x18 }, Run { lcn: Some(0x5624), clusters: 0x10 }, Run { lcn: None, clusters: 4 }]);
        assert!(runs(&[0x99, 1, 2]).is_empty());
    }

    #[test]
    fn garbage_never_panics() {
        let mut x = 1u32;
        for _ in 0..3000 {
            let mut r = record(1, 0, &[]);
            for b in &mut r[16..400] {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *b = (x >> 24) as u8;
            }
            r[22] |= 1;
            let _ = read(&r, 1, |_, _| {});
            let _ = main_data(&r).map(|a| (a.runs(), a.valid_len()));
            let _ = data_holders(&r);
        }
    }
}
