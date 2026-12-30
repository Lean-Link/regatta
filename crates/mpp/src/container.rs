//! The compound file an `.mpp` is, held in memory: its streams, and the empty rows set right.

use crate::MppError;
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};

/// The storage in which Project 2010 and every later version keep a plan. The name begins with three spaces.
pub const PLAN: &str = "/   114";

/// In the file's own list of properties: 1 for a password for opening, 2 for one for saving.
const PASSWORDS: u32 = 0x3540_0000;
/// There too: what every byte of the plan is scrambled with, if anything.
const SCRAMBLED: u32 = 0x3540_0007;

pub struct Container {
    file: cfb::CompoundFile<Cursor<Vec<u8>>>,
    size: u64,
}

impl Container {
    pub fn open(bytes: &[u8]) -> Result<Self, MppError> {
        let file = cfb::CompoundFile::open(Cursor::new(bytes.to_vec()))
            .map_err(|e| MppError::Damaged(format!("its container cannot be read ({e})")))?;
        Ok(Self { file, size: bytes.len() as u64 })
    }

    /// A stream of the plan, such as `TBkndTask/FixedData`. Empty when there is none, or when it claims
    /// to be larger than the whole file.
    pub fn stream(&mut self, name: &str) -> Vec<u8> {
        self.whole(&format!("{PLAN}/{name}"))
    }

    /// Whether the plan is scrambled: with a password for opening it, or the lighter way of older versions.
    /// The library misses the first, because Microsoft Project writes that mark in one byte.
    pub fn is_protected(&mut self) -> bool {
        let list = self.whole("/Props14");
        let list = properties(&list);
        let first = |key: u32| list.get(&key).and_then(|v| v.first()).copied().unwrap_or(0);
        first(PASSWORDS) & 1 != 0 || first(SCRAMBLED) != 0
    }

    fn whole(&mut self, path: &str) -> Vec<u8> {
        let mut out = vec![];
        if let Ok(s) = self.file.open_stream(path) {
            if s.len() > self.size || s.take(self.size).read_to_end(&mut out).is_err() {
                out.clear();
            }
        }
        out
    }

    /// An empty row of the sheet is kept as a short record that names its unique number before its row,
    /// where every other record names its row first. A reader that does not know takes an empty row for
    /// the task whose unique number happens to be that row. This turns the two round, in memory only,
    /// and gives the unique numbers of the empty rows.
    pub fn turn_empty_rows(&mut self, table: &str) -> HashSet<i64> {
        let (meta, mut data) = (self.stream(&format!("{table}/FixedMeta")), self.stream(&format!("{table}/FixedData")));
        let mut empty = HashSet::new();
        let list = format!("{table}/FixedMeta");
        for r in records(&list, &meta, &data).filter(|r| r.flags & 4 != 0).map(|r| r.at).collect::<Vec<_>>() {
            // Records of rows that never were have ff ff in their third and fourth byte.
            if r.len() != 16 || data[r.start + 2..r.start + 4] == [0xff, 0xff] {
                continue;
            }
            let (uid, row) = (u32_at(&data, r.start), u32_at(&data, r.start + 4));
            if let (Some(uid), Some(row)) = (uid, row) {
                empty.insert(i64::from(uid));
                data[r.start..r.start + 4].copy_from_slice(&row.to_le_bytes());
                data[r.start + 4..r.start + 8].copy_from_slice(&uid.to_le_bytes());
            }
        }
        if !empty.is_empty() {
            let written = self.file.open_stream(format!("{PLAN}/{table}/FixedData")).and_then(|mut s| {
                s.seek(SeekFrom::Start(0))?;
                s.write_all(&data)?;
                s.flush()
            });
            if written.is_err() {
                empty.clear();
            }
        }
        empty
    }

    /// Cuts what is left over of older saves off the lists of records, in memory only. The reader library goes by
    /// the length of a list, and would give a plan the last of its resources twice.
    pub fn drop_leftovers(&mut self) {
        for table in ["TBkndTask", "TBkndRsc", "TBkndCal", "TBkndAssn", "TBkndCons", "TBkndOutlCode"] {
            for part in ["Fixed", "Fixed2"] {
                let list = format!("{table}/{part}Meta");
                let (meta, data) = (self.stream(&list), self.stream(&format!("{table}/{part}Data")));
                let used = HEAD + entries(&list, &meta, &data).iter().map(|e| e.len()).sum::<usize>();
                if HEAD < used && used < meta.len() {
                    // When it does not work, the list stays as it was.
                    let _ = self.file.open_stream(format!("{PLAN}/{list}")).and_then(|mut s| s.set_len(used as u64));
                }
            }
        }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.file.into_inner().into_inner()
    }
}

/// The items of a list of properties: length, number, a mark, and the data, padded to an even length.
pub fn properties(b: &[u8]) -> HashMap<u32, &[u8]> {
    let (mut at, mut out) = (16, HashMap::new());
    while let (Some(length), Some(key)) = (u32_at(b, at), u32_at(b, at + 4)) {
        let from = at + 12;
        let Some(data) = from.checked_add(length as usize).and_then(|to| b.get(from..to)) else { break };
        out.entry(key).or_insert(data);
        at = from + data.len() + data.len() % 2;
    }
    out
}

/// One record of a table: what its entry in the list of records says, and where it stands.
pub struct Record<'a> {
    /// Its place in the list.
    pub number: usize,
    pub flags: u32,
    /// The whole entry; after the first eight bytes come the record's marks, one bit each.
    pub entry: &'a [u8],
    pub at: std::ops::Range<usize>,
}

impl Record<'_> {
    pub fn marked(&self, n: usize) -> bool {
        self.entry.get(8 + n / 8).is_some_and(|b| b >> (n % 8) & 1 == 1)
    }
}

/// How long an entry is in each list of records. A list may be longer than its records: when a file is saved
/// again after something was deleted, the entries move to the front, and what stood at the end stays there.
/// So the length cannot be had by dividing.
fn width(list: &str) -> usize {
    match list {
        "TBkndTask/FixedMeta" => 47,
        "TBkndTask/Fixed2Meta" => 96,
        "TBkndRsc/FixedMeta" => 37,
        "TBkndRsc/Fixed2Meta" => 51,
        "TBkndAssn/FixedMeta" => 34,
        "TBkndAssn/Fixed2Meta" => 53,
        "TBkndCons/Fixed2Meta" => 9,
        _ => 10,
    }
}

pub const HEAD: usize = 16;

/// The entries of a list of records. When the usual length does not fit, because another version of Microsoft
/// Project wrote the file, it is the longest one with which they point at places in the data in rising order.
fn entries<'a>(list: &str, meta: &'a [u8], data: &[u8]) -> Vec<&'a [u8]> {
    let count = u32_at(meta, 8).unwrap_or(0) as usize;
    let body = meta.get(HEAD..).unwrap_or_default();
    let most = body.len() / 8;
    if count == 0 || count > most {
        return vec![];
    }
    let fits = |width: usize| {
        let mut starts: Vec<u32> = body.chunks_exact(width).take(count).filter_map(|e| u32_at(e, 4)).collect();
        let rising = starts.is_sorted();
        starts.sort_unstable();
        starts.dedup();
        let inside = starts.last().is_some_and(|s| (*s as usize) < data.len());
        (starts.len() == count && inside, rising)
    };
    let others = (count..=most).filter(|n| body.len().is_multiple_of(*n)).map(|n| body.len() / n);
    let width = std::iter::once(width(list))
        .find(|w| body.len().is_multiple_of(*w) && body.len() / w >= count && fits(*w).0)
        .or_else(|| others.into_iter().find(|w| fits(*w) == (true, true)))
        // None fits: a damaged file, from which is taken what can be.
        .unwrap_or(body.len() / count);
    body.chunks_exact(width).take(count).collect()
}

/// The records of a table by its list (such as `TBkndTask/FixedMeta`) and data. Whatever does not fit is left out.
pub fn records<'a>(list: &str, meta: &'a [u8], data: &[u8]) -> impl Iterator<Item = Record<'a>> + use<'a> {
    let entries = entries(list, meta, data);
    let start = |e: &[u8]| u32_at(e, 4).unwrap_or(u32::MAX) as usize;
    let mut starts: Vec<usize> = entries.iter().map(|e| start(e)).filter(|s| *s < data.len()).collect();
    starts.sort_unstable();
    starts.dedup();
    let end = data.len();
    entries.into_iter().enumerate().filter_map(move |(number, entry)| {
        let from = start(entry);
        let i = starts.binary_search(&from).ok()?;
        let to = starts.get(i + 1).copied().unwrap_or(end);
        Some(Record { number, flags: u32_at(entry, 0)?, entry, at: from..to })
    })
}

fn bytes_at<const N: usize>(b: &[u8], at: usize) -> Option<[u8; N]> {
    b.get(at..at.checked_add(N)?)?.try_into().ok()
}
pub fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    bytes_at(b, at).map(u16::from_le_bytes)
}
pub fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    bytes_at(b, at).map(u32::from_le_bytes)
}
/// A number with decimals; one that is no number at all is left out.
pub fn f64_at(b: &[u8], at: usize) -> Option<f64> {
    bytes_at(b, at).map(f64::from_le_bytes).filter(|v| v.is_finite())
}
/// Text of two bytes a letter, up to the first zero.
pub fn text(b: &[u8]) -> String {
    let units = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|u| *u != 0);
    char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_that_lies_about_its_records_gives_only_those_that_are_there() {
        let mut meta = vec![0u8; 16];
        meta[8..12].copy_from_slice(&3u32.to_le_bytes());
        for (flags, at) in [(0u32, 0u32), (4, 4), (0, u32::MAX)] {
            meta.extend(flags.to_le_bytes());
            meta.extend(at.to_le_bytes());
        }
        let found: Vec<_> = records("", &meta, &[0; 10]).map(|r| (r.flags, r.at)).collect();
        assert_eq!(found, [(0, 0..4), (4, 4..10)]);
        // More records than bytes, no records, nothing at all.
        meta[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(records("", &meta, &[0; 10]).count(), 0);
        meta[8..12].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(records("", &meta, &[0; 10]).count(), 0);
        assert_eq!(records("", &[], &[]).count(), 0);
    }

    /// Two records are left of five; the list still has the length of five.
    #[test]
    fn a_list_with_leftovers_at_its_end_is_read_by_the_length_of_its_entries() {
        let mut meta = vec![0u8; 16];
        meta[8] = 2;
        for (flags, at) in [(0u32, 40u32), (0, 60), (0, 40), (0, 60), (2, 80)] {
            meta.extend(flags.to_le_bytes());
            meta.extend(at.to_le_bytes());
            meta.extend([0xdd, 0]);
        }
        let of = |list| records(list, &meta, &[0; 100]).map(|r| (r.at.start, r.marked(0))).collect::<Vec<_>>();
        assert_eq!(of("TBkndCons/FixedMeta"), [(40, true), (60, true)]);
        // The length of another list does not fit, so the right one is found.
        assert_eq!(of("TBkndCons/Fixed2Meta"), [(40, true), (60, true)]);
    }

    #[test]
    fn numbers_past_the_end_are_not_read() {
        assert_eq!((u16_at(&[1, 2], 1), u32_at(&[0; 4], usize::MAX), f64_at(&[0; 7], 0)), (None, None, None));
        assert_eq!(f64_at(&f64::NAN.to_le_bytes(), 0), None);
        assert_eq!(text(&[0x41, 0, 0x42, 0, 0, 0, 0x43, 0]), "AB");
    }
}
