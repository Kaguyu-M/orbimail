//! Reader of the Outlook data file format (Microsoft's public specification [MS-PST]).
//! Read only. Damaged parts give an error or an empty value, never a panic nor an endless loop.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::rc::Rc;

/// Value of a property.
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Int(i64),
    Float(f64),
    /// 100 ns since 1601
    Time(i64),
    Text(String),
    /// text in the code page of the message
    Ansi(Vec<u8>),
    Bytes(Vec<u8>),
    List(Vec<Vec<u8>>),
    /// node that holds an attached message
    Object(u32),
}

/// What a node is made of: its data and the nodes that depend on it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Node {
    data: u64,
    subs: u64,
}

pub struct Pst {
    file: RefCell<File>,
    len: u64,
    /// Outlook 2003 and later: identifiers and positions on 8 bytes
    wide: bool,
    crypt: u8,
    nodes: u64,
    blocks: u64,
    pages: RefCell<HashMap<u64, Rc<Vec<u8>>>>,
}

type Subs = HashMap<u32, Node>;

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

fn at<const N: usize>(b: &[u8], i: usize) -> io::Result<[u8; N]> {
    b.get(i..i.saturating_add(N)).and_then(|s| s.try_into().ok()).ok_or_else(|| bad("truncated"))
}
fn u16_at(b: &[u8], i: usize) -> io::Result<u16> {
    at(b, i).map(u16::from_le_bytes)
}
fn u32_at(b: &[u8], i: usize) -> io::Result<u32> {
    at(b, i).map(u32::from_le_bytes)
}

impl Pst {
    pub fn open(path: &Path) -> io::Result<Pst> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let mut h = vec![0u8; 564];
        file.read_exact(&mut h)?;
        if !h.starts_with(b"!BDN") {
            return Err(bad("not an Outlook data file"));
        }
        let wide = match u16_at(&h, 10)? {
            14 | 15 => false,
            23 => true,
            v => return Err(bad(&format!("version {v}"))),
        };
        let mut p = Pst { file: RefCell::new(file), len, wide, crypt: h[if wide { 513 } else { 461 }], nodes: 0, blocks: 0, pages: RefCell::default() };
        if p.crypt > 2 {
            return Err(bad("encrypted by Windows"));
        }
        (p.nodes, p.blocks) = if wide { (p.big(&h, 224)?, p.big(&h, 240)?) } else { (p.big(&h, 0xBC)?, p.big(&h, 0xC4)?) };
        Ok(p)
    }

    /// Size of an identifier or of a position.
    fn w(&self) -> usize {
        if self.wide { 8 } else { 4 }
    }

    fn big(&self, b: &[u8], i: usize) -> io::Result<u64> {
        if self.wide { at(b, i).map(u64::from_le_bytes) } else { u32_at(b, i).map(u64::from) }
    }

    fn bytes(&self, pos: u64, n: usize) -> io::Result<Vec<u8>> {
        if pos.saturating_add(n as u64) > self.len {
            return Err(bad("out of the file"));
        }
        let mut f = self.file.borrow_mut();
        f.seek(SeekFrom::Start(pos))?;
        let mut v = vec![0; n];
        f.read_exact(&mut v)?;
        Ok(v)
    }

    fn page(&self, pos: u64) -> io::Result<Rc<Vec<u8>>> {
        if let Some(p) = self.pages.borrow().get(&pos) {
            return Ok(p.clone());
        }
        let p = Rc::new(self.bytes(pos, 512)?);
        let mut c = self.pages.borrow_mut();
        if c.len() > 8000 {
            c.clear();
        }
        c.insert(pos, p.clone());
        Ok(p)
    }

    /// Entry of one of the two indexes of the file.
    fn find(&self, root: u64, key: u64) -> io::Result<Vec<u8>> {
        let mut pos = root;
        for _ in 0..12 {
            let p = self.page(pos)?;
            let end = if self.wide { 488 } else { 496 };
            let (n, size, level) = (usize::from(p[end]), usize::from(p[end + 2]), p[end + 3]);
            if size < 3 * self.w() || n * size > end {
                return Err(bad("index page"));
            }
            let key_at = |i: usize| self.big(&p, i * size);
            let (mut lo, mut hi) = (0, n);
            while lo < hi {
                let mid = (lo + hi) / 2;
                if key_at(mid)? <= key { lo = mid + 1 } else { hi = mid }
            }
            let i = lo.checked_sub(1).ok_or_else(|| bad("not found"))?;
            if level == 0 {
                return if key_at(i)? == key { Ok(p[i * size..(i + 1) * size].to_vec()) } else { Err(bad("not found")) };
            }
            pos = self.big(&p, i * size + 2 * self.w())?;
        }
        Err(bad("index too deep"))
    }

    pub fn node(&self, nid: u32) -> io::Result<Node> {
        let e = self.find(self.nodes, u64::from(nid))?;
        Ok(Node { data: self.big(&e, self.w())?, subs: self.big(&e, 2 * self.w())? })
    }

    fn block(&self, bid: u64) -> io::Result<Vec<u8>> {
        let bid = bid & !1;
        let e = self.find(self.blocks, bid)?;
        let mut b = self.bytes(self.big(&e, self.w())?, usize::from(u16_at(&e, 2 * self.w())?))?;
        // blocks of the format itself are never encoded
        if bid & 2 == 0 {
            match self.crypt {
                1 => b.iter_mut().for_each(|x| *x = TABLE[512 + usize::from(*x)]),
                2 => cyclic(&mut b, bid as u32),
                _ => {}
            }
        }
        Ok(b)
    }

    /// Blocks of data behind an identifier.
    fn data(&self, bid: u64) -> io::Result<Vec<Vec<u8>>> {
        let (mut out, mut total) = (vec![], 0);
        if bid != 0 {
            self.gather(bid, 0, &mut out, &mut total)?;
        }
        Ok(out)
    }

    fn gather(&self, bid: u64, depth: u8, out: &mut Vec<Vec<u8>>, total: &mut u64) -> io::Result<()> {
        let b = self.block(bid)?;
        if bid & 2 == 0 {
            *total += b.len() as u64;
            // more data than the file holds: it loops
            if *total > self.len {
                return Err(bad("data loops"));
            }
            out.push(b);
            return Ok(());
        }
        if depth > 2 || b.first() != Some(&1) {
            return Err(bad("data tree"));
        }
        for i in 0..usize::from(u16_at(&b, 2)?) {
            self.gather(self.big(&b, 8 + i * self.w())?, depth + 1, out, total)?;
        }
        Ok(())
    }

    fn subs(&self, bid: u64) -> io::Result<Subs> {
        let mut out = Subs::new();
        if bid != 0 {
            self.sub_block(bid, 0, &mut out)?;
        }
        Ok(out)
    }

    fn sub_block(&self, bid: u64, depth: u8, out: &mut Subs) -> io::Result<()> {
        let b = self.block(bid)?;
        if b.first() != Some(&2) || depth > 2 {
            return Err(bad("node tree"));
        }
        let (w, start) = (self.w(), if self.wide { 8 } else { 4 });
        for i in 0..usize::from(u16_at(&b, 2)?) {
            if b[1] == 0 {
                let e = start + i * 3 * w;
                out.insert(u32_at(&b, e)?, Node { data: self.big(&b, e + w)?, subs: self.big(&b, e + 2 * w)? });
            } else {
                self.sub_block(self.big(&b, start + i * 2 * w + w)?, depth + 1, out)?;
            }
        }
        Ok(())
    }
}

pub fn utf16(b: &[u8]) -> String {
    String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())
}

fn cyclic(b: &mut [u8], key: u32) {
    let mut k = (key ^ (key >> 16)) as u16;
    for x in b {
        let [lo, hi] = k.to_le_bytes();
        let t = |i: usize, v: u8| TABLE[i + usize::from(v)];
        *x = t(512, t(256, t(0, x.wrapping_add(lo)).wrapping_add(hi)).wrapping_sub(hi)).wrapping_sub(lo);
        k = k.wrapping_add(1);
    }
}

/// Small allocations inside the data of a node.
struct Heap {
    blocks: Vec<Vec<u8>>,
    subs: Subs,
}

impl Heap {
    fn new(p: &Pst, n: Node, kind: u8) -> io::Result<Heap> {
        let h = Heap { blocks: p.data(n.data)?, subs: p.subs(n.subs)? };
        match h.blocks.first() {
            Some(b) if b.get(2) == Some(&0xEC) && b.get(3) == Some(&kind) => Ok(h),
            _ => Err(bad("node of another kind")),
        }
    }

    fn root(&self) -> io::Result<u32> {
        u32_at(&self.blocks[0], 4)
    }

    fn get(&self, hid: u32) -> io::Result<&[u8]> {
        if hid == 0 {
            return Ok(&[]);
        }
        let (i, b) = ((hid >> 5 & 0x7FF) as usize, (hid >> 16) as usize);
        let b = self.blocks.get(b).ok_or_else(|| bad("heap"))?;
        let map = usize::from(u16_at(b, 0)?);
        if i == 0 || i > usize::from(u16_at(b, map)?) {
            return Err(bad("heap"));
        }
        let (s, e) = (u16_at(b, map + 2 + 2 * i)?, u16_at(b, map + 4 + 2 * i)?);
        b.get(usize::from(s)..usize::from(e)).ok_or_else(|| bad("heap"))
    }

    /// Records of a tree kept in the heap, in the order of their keys.
    fn tree(&self, hid: u32) -> io::Result<Vec<&[u8]>> {
        let h = self.get(hid)?;
        if h.first() != Some(&0xB5) || h.len() < 8 {
            return Err(bad("tree"));
        }
        let (key, size, levels) = (usize::from(h[1]), usize::from(h[2]), h[3]);
        let mut l = vec![u32_at(h, 4)?];
        for _ in 0..levels {
            let mut next = vec![];
            for x in l {
                for e in self.get(x)?.chunks_exact(key + 4) {
                    next.push(u32_at(e, key)?);
                }
            }
            if next.len() > 1_000_000 {
                return Err(bad("tree"));
            }
            l = next;
        }
        let mut out = vec![];
        for x in l.into_iter().filter(|x| *x != 0) {
            out.extend(self.get(x)?.chunks_exact((key + size).max(1)));
        }
        Ok(out)
    }

    /// Data of a value: in the heap, or in a node of its own.
    fn long(&self, p: &Pst, id: u32) -> io::Result<Vec<u8>> {
        if id & 0x1F == 0 {
            return self.get(id).map(<[u8]>::to_vec);
        }
        let n = self.subs.get(&id).ok_or_else(|| bad("missing node"))?;
        Ok(p.data(n.data)?.concat())
    }

    /// `raw`: the 1 to 8 bytes kept with the property or in the row.
    fn value(&self, p: &Pst, kind: u16, raw: &[u8]) -> io::Result<Val> {
        let small = |n: usize| {
            let mut b = [0u8; 8];
            b[..n].copy_from_slice(raw.get(..n).ok_or_else(|| bad("truncated"))?);
            Ok::<_, io::Error>(i64::from_le_bytes(b))
        };
        // 8 bytes do not fit beside a property: then they are in the heap
        let eight = || if raw.len() == 8 { at(raw, 0).map(i64::from_le_bytes) } else { at(&self.long(p, u32_at(raw, 0)?)?, 0).map(i64::from_le_bytes) };
        let long = || self.long(p, u32_at(raw, 0)?);
        Ok(match kind {
            0x02 => Val::Int(i64::from(small(2)? as i16)),
            0x03 | 0x0A => Val::Int(i64::from(small(4)? as i32)),
            0x0B => Val::Int(i64::from(small(1)? != 0)),
            0x05 | 0x07 => Val::Float(f64::from_bits(eight()? as u64)),
            0x06 | 0x14 => Val::Int(eight()?),
            0x40 => Val::Time(eight()?),
            0x0D => Val::Object(u32_at(&long()?, 0)?),
            0x1E => Val::Ansi(long()?),
            0x1F => Val::Text(utf16(&long()?)),
            0x48 | 0x102 => Val::Bytes(long()?),
            0x1102 => {
                let b = long()?;
                let n = u32_at(&b, 0)? as usize;
                let starts = (0..n.min(b.len() / 4)).map(|i| u32_at(&b, 4 + 4 * i).map(|x| x as usize)).collect::<io::Result<Vec<_>>>()?;
                let end = |i: usize| starts.get(i + 1).copied().unwrap_or(b.len());
                Val::List(starts.iter().enumerate().filter_map(|(i, s)| b.get(*s..end(i)).map(<[u8]>::to_vec)).collect())
            }
            _ => return Err(bad("type of value")),
        })
    }
}

/// Properties of a message, a folder, an attachment… read on demand.
pub struct Props {
    pst: Rc<Pst>,
    heap: Heap,
    list: BTreeMap<u16, (u16, [u8; 4])>,
}

impl Props {
    pub fn new(pst: &Rc<Pst>, n: Node) -> io::Result<Props> {
        let heap = Heap::new(pst, n, 0xBC)?;
        let mut list = BTreeMap::new();
        for r in heap.tree(heap.root()?)? {
            list.insert(u16_at(r, 0)?, (u16_at(r, 2)?, at(r, 4)?));
        }
        Ok(Props { pst: pst.clone(), heap, list })
    }

    pub fn get(&self, id: u16) -> Option<Val> {
        let (kind, raw) = self.list.get(&id)?;
        self.heap.value(&self.pst, *kind, raw).ok()
    }

    /// Node that depends on this one.
    pub fn sub(&self, nid: u32) -> Option<Node> {
        self.heap.subs.get(&nid).copied()
    }
}

/// List of folders, messages, recipients or attachments.
pub struct Table {
    pst: Rc<Pst>,
    heap: Heap,
    /// property → (type, position, size, bit that tells it is there)
    cols: HashMap<u16, (u16, usize, usize, usize)>,
    /// start of the bits above
    bits: usize,
    width: usize,
    rows: Vec<Vec<u8>>,
    /// (identifier, number of the row)
    index: Vec<(u32, usize)>,
}

impl Table {
    pub fn new(pst: &Rc<Pst>, n: Node) -> io::Result<Table> {
        let heap = Heap::new(pst, n, 0x7C)?;
        let info = heap.get(heap.root()?)?;
        let mut cols = HashMap::new();
        for i in 0..usize::from(*info.get(1).ok_or_else(|| bad("table"))?) {
            let c = 22 + 8 * i;
            let last: [u8; 2] = at(info, c + 6)?;
            cols.insert(u16_at(info, c + 2)?, (u16_at(info, c)?, usize::from(u16_at(info, c + 4)?), usize::from(last[0]), usize::from(last[1])));
        }
        let (bits, width) = (usize::from(u16_at(info, 6)?), usize::from(u16_at(info, 8)?));
        if width < 4 {
            return Err(bad("table"));
        }
        let (by_id, hnid) = (u32_at(info, 10)?, u32_at(info, 14)?);
        let rows = if hnid & 0x1F == 0 { vec![heap.get(hnid)?.to_vec()] } else { pst.data(heap.subs.get(&hnid).ok_or_else(|| bad("table"))?.data)? };
        let mut index = vec![];
        for r in heap.tree(by_id)? {
            index.push((u32_at(r, 0)?, if r.len() >= 8 { u32_at(r, 4)? as usize } else { usize::from(u16_at(r, 4)?) }));
        }
        index.sort_by_key(|x| x.1);
        Ok(Table { pst: pst.clone(), heap, cols, bits, width, rows, index })
    }

    /// Identifier of every row.
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.index.iter().map(|x| x.0)
    }

    pub fn count(&self) -> usize {
        self.index.len()
    }

    pub fn cell(&self, row: usize, id: u16) -> Option<Val> {
        let (kind, start, size, bit) = *self.cols.get(&id)?;
        // a row never spreads over two blocks
        let per = self.rows.first()?.len() / self.width;
        let n = self.index.get(row)?.1;
        let r = self.rows.get(n.checked_div(per)?)?.get(n % per * self.width..(n % per + 1) * self.width)?;
        let there = r.get(self.bits + bit / 8)? >> (7 - bit % 8) & 1 == 1;
        there.then(|| self.heap.value(&self.pst, kind, r.get(start..start + size)?).ok()).flatten()
    }
}

/// Substitutions of the format: the one that encodes, the one of the "cyclic" encoding, the one
/// that decodes.
#[rustfmt::skip]
static TABLE: [u8; 768] = [
    65, 54, 19, 98, 168, 33, 110, 187, 244, 22, 204, 4, 127, 100, 232, 93, 30, 242, 203, 42, 116, 197, 94, 53,
    210, 149, 71, 158, 150, 45, 154, 136, 76, 125, 132, 63, 219, 172, 49, 182, 72, 95, 246, 196, 216, 57, 139, 231,
    35, 59, 56, 142, 200, 193, 223, 37, 177, 32, 165, 70, 96, 78, 156, 251, 170, 211, 86, 81, 69, 124, 85, 0,
    7, 201, 43, 157, 133, 155, 9, 160, 143, 173, 179, 15, 99, 171, 137, 75, 215, 167, 21, 90, 113, 102, 66, 191,
    38, 74, 107, 152, 250, 234, 119, 83, 178, 112, 5, 44, 253, 89, 58, 134, 126, 206, 6, 235, 130, 120, 87, 199,
    141, 67, 175, 180, 28, 212, 91, 205, 226, 233, 39, 79, 195, 8, 114, 128, 207, 176, 239, 245, 40, 109, 190, 48,
    77, 52, 146, 213, 14, 60, 34, 50, 229, 228, 249, 159, 194, 209, 10, 129, 18, 225, 238, 145, 131, 118, 227, 151,
    230, 97, 138, 23, 121, 164, 183, 220, 144, 122, 92, 140, 2, 166, 202, 105, 222, 80, 26, 17, 147, 185, 82, 135,
    88, 252, 237, 29, 55, 73, 27, 106, 224, 41, 51, 153, 189, 108, 217, 148, 243, 64, 84, 111, 240, 198, 115, 184,
    214, 62, 101, 24, 68, 31, 221, 103, 16, 241, 12, 25, 236, 174, 3, 161, 20, 123, 169, 11, 255, 248, 163, 192,
    162, 1, 247, 46, 188, 36, 104, 117, 13, 254, 186, 47, 181, 208, 218, 61, 20, 83, 15, 86, 179, 200, 122, 156,
    235, 101, 72, 23, 22, 21, 159, 2, 204, 84, 124, 131, 0, 13, 12, 11, 162, 98, 168, 118, 219, 217, 237, 199,
    197, 164, 220, 172, 133, 116, 214, 208, 167, 155, 174, 154, 150, 113, 102, 195, 99, 153, 184, 221, 115, 146, 142, 132,
    125, 165, 94, 209, 93, 147, 177, 87, 81, 80, 128, 137, 82, 148, 79, 78, 10, 107, 188, 141, 127, 110, 71, 70,
    65, 64, 68, 1, 17, 203, 3, 63, 247, 244, 225, 169, 143, 60, 58, 249, 251, 240, 25, 48, 130, 9, 46, 201,
    157, 160, 134, 73, 238, 111, 77, 109, 196, 45, 129, 52, 37, 135, 27, 136, 170, 252, 6, 161, 18, 56, 253, 76,
    66, 114, 100, 19, 55, 36, 106, 117, 119, 67, 255, 230, 180, 75, 54, 92, 228, 216, 53, 61, 69, 185, 44, 236,
    183, 49, 43, 41, 7, 104, 163, 14, 105, 123, 24, 158, 33, 57, 190, 40, 26, 91, 120, 245, 35, 202, 42, 176,
    175, 62, 254, 4, 140, 231, 229, 152, 50, 149, 211, 246, 74, 232, 166, 234, 233, 243, 213, 47, 112, 32, 242, 31,
    5, 103, 173, 85, 16, 206, 205, 227, 39, 59, 218, 186, 215, 194, 38, 212, 145, 29, 210, 28, 34, 51, 248, 250,
    241, 90, 239, 207, 144, 182, 139, 181, 189, 192, 191, 8, 151, 30, 108, 226, 97, 224, 198, 193, 89, 171, 187, 88,
    222, 95, 223, 96, 121, 126, 178, 138, 71, 241, 180, 230, 11, 106, 114, 72, 133, 78, 158, 235, 226, 248, 148, 83,
    224, 187, 160, 2, 232, 90, 9, 171, 219, 227, 186, 198, 124, 195, 16, 221, 57, 5, 150, 48, 245, 55, 96, 130,
    140, 201, 19, 74, 107, 29, 243, 251, 143, 38, 151, 202, 145, 23, 1, 196, 50, 45, 110, 49, 149, 255, 217, 35,
    209, 0, 94, 121, 220, 68, 59, 26, 40, 197, 97, 87, 32, 144, 61, 131, 185, 67, 190, 103, 210, 70, 66, 118,
    192, 109, 91, 126, 178, 15, 22, 41, 60, 169, 3, 84, 13, 218, 93, 223, 246, 183, 199, 98, 205, 141, 6, 211,
    105, 92, 134, 214, 20, 247, 165, 102, 117, 172, 177, 233, 69, 33, 112, 12, 135, 159, 116, 164, 34, 76, 111, 191,
    31, 86, 170, 46, 179, 120, 51, 80, 176, 163, 146, 188, 207, 25, 28, 167, 99, 203, 30, 77, 62, 75, 27, 155,
    79, 231, 240, 238, 173, 58, 181, 89, 4, 234, 64, 85, 37, 81, 229, 122, 137, 56, 104, 82, 123, 252, 39, 174,
    215, 189, 250, 7, 244, 204, 142, 95, 239, 53, 156, 132, 43, 21, 213, 119, 52, 73, 182, 18, 10, 127, 113, 136,
    253, 157, 24, 65, 125, 147, 216, 88, 44, 206, 254, 36, 175, 222, 184, 54, 200, 161, 128, 166, 153, 152, 168, 47,
    14, 129, 101, 115, 228, 194, 162, 138, 212, 225, 17, 208, 8, 139, 42, 242, 237, 154, 100, 63, 193, 108, 249, 236,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodings() {
        let mut b: Vec<u8> = (0..=255).collect();
        let plain = b.clone();
        assert!((0..256).all(|i| TABLE[512 + usize::from(TABLE[i])] == i as u8));
        cyclic(&mut b, 0x1234_5678);
        assert_ne!(b, plain);
        cyclic(&mut b, 0x1234_5678);
        assert_eq!(b, plain);
    }

    #[test]
    fn values() {
        // heap of one block: header, "AB", a list of two values
        let list = [&[2u8, 0, 0, 0, 12, 0, 0, 0, 13, 0, 0, 0][..], b"xyz"].concat();
        let mut b = vec![0, 0, 0xEC, 0xBC, 0, 0, 0, 0, 0, 0, 0, 0, b'A', 0, b'B', 0];
        b.extend(&list);
        let map = b.len() as u16;
        b[..2].copy_from_slice(&map.to_le_bytes());
        for x in [2u16, 0, 12, 16, map] {
            b.extend(x.to_le_bytes());
        }
        let h = Heap { blocks: vec![b], subs: Subs::new() };
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("x"), b"").unwrap();
        let p = Pst { file: RefCell::new(File::open(d.path().join("x")).unwrap()), len: 0, wide: true, crypt: 0, nodes: 0, blocks: 0, pages: RefCell::default() };
        assert_eq!(h.value(&p, 0x1F, &0x20u32.to_le_bytes()).unwrap(), Val::Text("AB".into()));
        assert_eq!(h.value(&p, 0x1102, &0x40u32.to_le_bytes()).unwrap(), Val::List(vec![b"x".to_vec(), b"yz".to_vec()]));
        assert_eq!(h.value(&p, 0x02, &[0xFF, 0xFF, 0, 0]).unwrap(), Val::Int(-1));
        assert_eq!(h.value(&p, 0x1F, &[0; 4]).unwrap(), Val::Text(String::new()));
        assert!(h.value(&p, 0x1F, &0x60u32.to_le_bytes()).is_err() && h.value(&p, 0x1F, &0x21u32.to_le_bytes()).is_err());
        assert!(p.node(0x21).is_err());
        assert!(Pst::open(&d.path().join("x")).is_err());
    }
}
