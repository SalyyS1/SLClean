//! Danh mục toàn bộ file của một ổ NTFS, đọc thẳng từ bảng file ($MFT) trong vài giây thay vì mở
//! từng thư mục. Cần quyền quản trị; thiếu quyền, ổ không phải NTFS, hay có gì lạ thì nơi gọi
//! quay về cách liệt kê thường của Windows.
//!
//! Đây là ảnh chụp một thời điểm, chỉ dùng để vẽ bản đồ ổ đĩa, không bao giờ dùng khi xoá. Quét
//! cache và thư mục build không dùng: đo trên máy thật thì dựng danh mục lâu bằng quét thường.

use crate::disk_entries::DiskEntry;
use crate::ntfs_record::{self as ntfs, split_ref, Piece, RESERVED, ROOT};
use crate::parallel;
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::File;
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::io;
use std::path::{Component, Path, Prefix};

/// Số byte $MFT đọc mỗi lần, và số lần đọc cùng lúc.
const CHUNK: u64 = 512 * 1024;
const READERS: usize = 8;
const ATTR_LINK_TAG: u32 = 0x2000_0000;
const NO_RECORD: u32 = u32::MAX;

#[derive(Clone, Copy, Default)]
struct Node {
    allocated: u64,
    created: u32,
    modified: u32,
    seq: u16,
    used: bool,
    is_dir: bool,
    is_link: bool,
}

#[derive(Clone, Copy)]
struct Name {
    parent: u32,
    parent_seq: u16,
    record: u32,
    at: u32,
    len: u8,
}

pub struct Volume {
    nodes: Vec<Node>,
    /// Xếp theo thư mục cha; `starts[n]..starts[n + 1]` là các con của bản ghi n.
    names: Vec<Name>,
    starts: Vec<u32>,
    text: Vec<u16>,
    /// (thư mục cha, tên chữ thường) → bản ghi của thư mục con.
    folders: HashMap<u64, u32, BuildHasherDefault<DefaultHasher>>,
}

#[derive(Default)]
struct Part {
    pieces: Vec<Piece>,
    names: Vec<Name>,
    text: Vec<u16>,
}

fn epoch(filetime: u64) -> u32 {
    (filetime / 10_000_000).saturating_sub(11_644_473_600).min(u32::MAX as u64) as u32
}

fn folder_key(parent: u32, name: &str) -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one((parent, name.to_lowercase()))
}

fn parse(bytes: &mut [u8], record_size: usize, first: u32) -> Part {
    let mut part = Part::default();
    for (i, record) in bytes.chunks_exact_mut(record_size).enumerate() {
        if !ntfs::repair(record) {
            continue;
        }
        let number = first + i as u32;
        let (names, text) = (&mut part.names, &mut part.text);
        let before = names.len();
        let piece = ntfs::read(record, number, |parent, name| {
            let (parent, parent_seq) = split_ref(parent);
            names.push(Name { parent, parent_seq, record: number, at: text.len() as u32, len: (name.len() / 2) as u8 });
            text.extend(name.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])));
        });
        if let Some(piece) = piece {
            // Tên nằm ở bản ghi phụ vẫn là tên của file chủ.
            names[before..].iter_mut().for_each(|n| n.record = piece.owner);
            part.pieces.push(piece);
        }
    }
    part
}

fn bad(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// Đọc thẳng từ ổ đĩa phải bắt đầu và kết thúc ở ranh giới sector; 4096 đúng với mọi loại ổ.
const SECTOR: u64 = 4096;

fn read_at(file: &File, at: u64, len: usize) -> io::Result<Vec<u8>> {
    let skip = (at % SECTOR) as usize;
    let mut buf = read_sectors(file, at - skip as u64, (skip + len).next_multiple_of(SECTOR as usize))?;
    buf.truncate(skip + len);
    if skip > 0 {
        buf.drain(..skip);
    }
    Ok(buf)
}

#[cfg(windows)]
fn read_sectors(file: &File, at: u64, len: usize) -> io::Result<Vec<u8>> {
    use std::os::windows::fs::FileExt;
    let mut buf = vec![0u8; len];
    let mut done = 0;
    while done < len {
        match file.seek_read(&mut buf[done..], at + done as u64)? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            n => done += n,
        }
    }
    Ok(buf)
}

#[cfg(not(windows))]
fn read_sectors(_: &File, _: u64, _: usize) -> io::Result<Vec<u8>> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Đọc `len` byte tại vị trí `at` của một file có các đoạn `runs`.
fn read_stream(disk: &File, runs: &[ntfs::Run], cluster: u64, mut at: u64, len: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(len);
    for r in runs {
        let size = r.clusters * cluster;
        if at >= size {
            at -= size;
            continue;
        }
        let take = (size - at).min((len - out.len()) as u64);
        let lcn = r.lcn.ok_or_else(|| bad("hole"))?;
        out.extend(read_at(disk, lcn * cluster + at, take as usize)?);
        at = 0;
        if out.len() == len {
            return Ok(out);
        }
    }
    Err(io::ErrorKind::UnexpectedEof.into())
}

impl Volume {
    /// Danh mục của ổ có gốc là `root`; None khi không đọc được bảng file.
    pub fn of(root: &Path) -> Option<Volume> {
        let Some(Component::Prefix(p)) = root.components().next() else { return None };
        match p.kind() {
            Prefix::Disk(d) if crate::elevation::is_elevated() => Volume::read(d as char).ok(),
            _ => None,
        }
    }

    pub fn read(drive: char) -> io::Result<Volume> {
        #[cfg(test)]
        let t = std::time::Instant::now();
        let name = format!(r"\\.\{drive}:");
        // Bảng file mới nhất có thể còn trong bộ nhớ đệm; bảo Windows ghi xuống trước khi đọc.
        // Handle ghi này chỉ dùng cho đúng việc đó.
        let _ = File::options().read(true).write(true).open(&name).and_then(|f| f.sync_all());
        #[cfg(test)]
        println!("  {drive}: flushed at {:.2?}", t.elapsed());
        let disk = File::open(&name)?;

        let boot = read_at(&disk, 0, 4096)?;
        if boot.get(3..11) != Some(b"NTFS    ") {
            return Err(bad("not NTFS"));
        }
        let sector = u16::from_le_bytes([boot[11], boot[12]]) as u64;
        let per_cluster = if boot[13] > 243 { 1u64 << (256 - boot[13] as u32) } else { boot[13] as u64 };
        let cluster = sector * per_cluster;
        let size_code = boot[64] as i8;
        let record_size = if size_code > 0 { size_code as u64 * cluster } else { 1u64 << size_code.unsigned_abs().min(31) };
        if !(512..=65536).contains(&record_size) || !record_size.is_multiple_of(512) || cluster == 0 || cluster % 512 != 0 {
            return Err(bad("boot sector"));
        }

        let Table { runs, len, in_use } = find_table(&disk, ntfs::u64_at(&boot, 48).unwrap_or(0) * cluster, cluster, record_size as usize)?;
        let count = len / record_size;
        if count > u32::MAX as u64 / 2 {
            return Err(bad("table size"));
        }
        let chunk = CHUNK / record_size * record_size;
        let starts: Vec<u64> = (0..count * record_size).step_by(chunk as usize).filter(|at| {
            // Sau khi xoá nhiều file, phần lớn bảng là ô trống: không đọc những đoạn đó.
            let (from, to) = (at / record_size / 8, (at + chunk) / record_size / 8 + 1);
            in_use.as_ref().is_none_or(|map| map.iter().skip(from as usize).take((to - from) as usize).any(|b| *b != 0))
        }).collect();
        let parts = parallel::map(starts, READERS, |at| {
            let take = chunk.min(count * record_size - at) as usize;
            read_stream(&disk, &runs, cluster, at, take).map(|mut b| {
                let mut part = parse(&mut b, record_size as usize, (at / record_size) as u32);
                for p in part.pieces.iter_mut() {
                    let tag = p.reparse_at.and_then(|lcn| ntfs::u32_at(&read_at(&disk, lcn * cluster, 4).ok()?, 0));
                    p.reparse_tag = tag.or(p.reparse_tag);
                }
                part
            })
        });
        let parts = parts.into_iter().collect::<io::Result<_>>()?;
        #[cfg(test)]
        println!("  {drive}: {count} records read at {:.2?}", t.elapsed());
        let v = Volume::assemble(parts, count as usize);
        #[cfg(test)]
        println!("  {drive}: ready at {:.2?}", t.elapsed());
        Ok(v)
    }

    fn assemble(parts: Vec<Part>, count: usize) -> Volume {
        let mut nodes = vec![Node::default(); count];
        // File chủ trước, để biết bản ghi phụ nào còn khớp số lần dùng lại.
        for p in parts.iter().flat_map(|p| &p.pieces).filter(|p| !p.extra) {
            nodes[p.owner as usize] = Node { seq: p.seq, used: true, is_dir: p.is_dir, ..Node::default() };
        }
        let mut packed = Vec::new();
        for p in parts.iter().flat_map(|p| &p.pieces) {
            let Some(n) = nodes.get_mut(p.owner as usize).filter(|n| n.used && n.seq == p.seq) else { continue };
            if let Some((created, modified)) = p.times {
                (n.created, n.modified) = (epoch(created), epoch(modified));
            }
            if let Some(a) = p.allocated.filter(|_| !n.is_dir) {
                n.allocated = a;
            }
            n.is_link |= p.reparse_tag.is_some_and(|t| t & ATTR_LINK_TAG != 0);
            packed.extend(p.packed.map(|a| (p.owner, a)));
        }
        for (record, a) in packed {
            let n = &mut nodes[record as usize];
            if n.allocated == 0 {
                n.allocated = a;
            }
        }

        let mut text = Vec::with_capacity(parts.iter().map(|p| p.text.len()).sum());
        let mut names: Vec<Name> = Vec::with_capacity(parts.iter().map(|p| p.names.len()).sum());
        for p in parts {
            let shift = text.len() as u32;
            text.extend(p.text);
            names.extend(p.names.into_iter().map(|n| Name { at: n.at + shift, ..n }));
        }
        names.retain(|n| {
            let live = |r: u32| nodes.get(r as usize).filter(|x| x.used);
            n.record >= RESERVED && live(n.record).is_some() && live(n.parent).is_some_and(|p| p.is_dir && p.seq == n.parent_seq)
        });
        names.sort_unstable_by_key(|n| n.parent);
        let mut starts = vec![0u32; count + 1];
        for n in &names {
            starts[n.parent as usize + 1] += 1;
        }
        for i in 1..starts.len() {
            starts[i] += starts[i - 1];
        }

        let mut v = Volume { nodes, names, starts, text, folders: HashMap::default() };
        let mut folders: HashMap<u64, u32, _> = HashMap::default();
        for n in v.names.iter().filter(|n| v.nodes[n.record as usize].is_dir) {
            // Hai tên chỉ khác hoa thường (thư mục của WSL): để Windows trả lời.
            folders.entry(folder_key(n.parent, &v.name(n).to_string_lossy())).and_modify(|r| *r = NO_RECORD).or_insert(n.record);
        }
        v.folders = folders;
        v
    }

    fn name(&self, n: &Name) -> OsString {
        let raw = &self.text[n.at as usize..n.at as usize + n.len as usize];
        #[cfg(windows)]
        return std::os::windows::ffi::OsStringExt::from_wide(raw);
        #[cfg(not(windows))]
        return String::from_utf16_lossy(raw).into();
    }

    fn find(&self, dir: &Path) -> Option<u32> {
        let mut at = ROOT;
        for c in dir.components() {
            match c {
                Component::Prefix(_) | Component::RootDir => {}
                Component::Normal(n) => {
                    at = *self.folders.get(&folder_key(at, &n.to_string_lossy()))?;
                    // Đường dẫn đi xuyên qua junction thì đích có thể ở ổ khác.
                    if self.nodes.get(at as usize)?.is_link {
                        return None;
                    }
                }
                _ => return None,
            }
        }
        (dir.is_absolute() && self.nodes.get(at as usize)?.is_dir).then_some(at)
    }

    /// Các mục trong một thư mục; None khi danh mục không chắc chắn trả lời được.
    pub fn list(&self, dir: &Path) -> Option<Vec<DiskEntry>> {
        let at = self.find(dir)? as usize;
        let children = &self.names[self.starts[at] as usize..self.starts[at + 1] as usize];
        Some(children.iter().map(|n| {
            let node = &self.nodes[n.record as usize];
            DiskEntry {
                name: self.name(n),
                is_dir: node.is_dir,
                is_link: node.is_link,
                allocated: node.allocated,
                created: node.created as u64,
                modified: node.modified as u64,
                file_id: (node.seq as u64) << 48 | n.record as u64,
            }
        }).collect())
    }
}

struct Table {
    /// Các đoạn đĩa chứa $MFT.
    runs: Vec<ntfs::Run>,
    /// Độ dài phần đã dùng.
    len: u64,
    in_use: Option<Vec<u8>>,
}

/// Tìm vị trí của $MFT từ bản ghi đầu tiên của chính nó. Bảng bị phân mảnh nặng thì danh sách đoạn nằm
/// rải ở các bản ghi phụ, bản thân chúng nằm trong phần đầu bảng.
fn find_table(disk: &File, at: u64, cluster: u64, record_size: usize) -> io::Result<Table> {
    let mut first = read_at(disk, at, record_size)?;
    if !ntfs::repair(&mut first) {
        return Err(bad("$MFT record"));
    }
    let data = ntfs::main_data(&first).ok_or_else(|| bad("$MFT data"))?;
    let len = data.valid_len().ok_or_else(|| bad("$MFT length"))?;
    let mut runs = data.runs();
    if let Some(list) = ntfs::attribute_list(&first) {
        let list = match list.value() {
            Some(v) => v.to_vec(),
            None => read_stream(disk, &list.runs(), cluster, 0, list.valid_len().filter(|l| *l < 1 << 20).ok_or_else(|| bad("list"))? as usize)?,
        };
        let mut more = Vec::new();
        for r in ntfs::data_holders(&list).into_iter().filter(|r| *r != 0) {
            let mut record = read_stream(disk, &runs, cluster, r as u64 * record_size as u64, record_size)?;
            if !ntfs::repair(&mut record) {
                return Err(bad("$MFT extension"));
            }
            let part = ntfs::main_data(&record).ok_or_else(|| bad("$MFT extension data"))?;
            more.push((part.first_vcn(), part.runs()));
            // Bản ghi phụ kế tiếp có thể nằm trong đoạn vừa biết.
            more.sort_by_key(|m| m.0);
            let known: u64 = runs.iter().map(|r| r.clusters).sum();
            if more[0].0 == known {
                runs.extend(more.remove(0).1);
            }
        }
        if !more.is_empty() {
            return Err(bad("$MFT runs out of order"));
        }
    }
    if runs.iter().map(|r| r.clusters * cluster).sum::<u64>() < len {
        return Err(bad("$MFT runs incomplete"));
    }
    let in_use = ntfs::in_use_bitmap(&first).and_then(|b| match b.value() {
        Some(v) => Some(v.to_vec()),
        None => read_stream(disk, &b.runs(), cluster, 0, b.valid_len().filter(|l| *l < 1 << 30)? as usize).ok(),
    });
    Ok(Table { runs, len, in_use: in_use.filter(|b| b.len() as u64 * 8 >= len / record_size as u64) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(files: &[(u32, bool, u64, &[(u32, &str)])]) -> Part {
        let mut p = Part::default();
        for (number, is_dir, allocated, names) in files {
            p.pieces.push(Piece { owner: *number, seq: 1, is_dir: *is_dir, allocated: Some(*allocated), ..Piece::default() });
            for (parent, name) in *names {
                let at = p.text.len() as u32;
                p.text.extend(name.encode_utf16());
                p.names.push(Name { parent: *parent, parent_seq: 1, record: *number, at, len: name.encode_utf16().count() as u8 });
            }
        }
        p
    }

    #[cfg(windows)]
    #[test]
    fn folders_are_found_by_name_and_links_share_an_id() {
        let a = part(&[(5, true, 0, &[(5, ".")]), (30, true, 0, &[(5, "Thư Mục")]), (31, false, 4096, &[(30, "a"), (30, "b")])]);
        let b = part(&[(40, true, 0, &[(5, "Src")]), (41, true, 0, &[(5, "src")]), (6, false, 9, &[(5, "$Bitmap")])]);
        let v = Volume::assemble(vec![a, b], 64);
        let got = v.list(Path::new(r"D:\thư mục")).unwrap();
        assert_eq!(got.iter().map(|e| (e.name.to_str().unwrap(), e.allocated)).collect::<Vec<_>>(), [("a", 4096), ("b", 4096)]);
        assert_eq!(got[0].file_id, got[1].file_id);
        assert_eq!(v.list(Path::new(r"D:\")).unwrap().len(), 3, "NTFS's own files stay hidden");
        assert!(v.list(Path::new(r"D:\src")).is_none(), "names differing only by case are left to Windows");
        assert!(v.list(Path::new(r"D:\nope")).is_none());
        assert!(v.list(Path::new(r"thư mục")).is_none());
    }
}
