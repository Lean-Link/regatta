//! Other files a plan points to: plans inserted in it, and tasks of other plans that its tasks are linked to.

use crate::container::{text, u16_at, u32_at, Container};
use crate::tables::beside;
use std::collections::HashMap;

/// In the properties of the plan: the other files.
pub const FILES: u32 = 0x0240_00a2;
/// Beside a task that stands for another plan: where the numbers of that plan's tasks begin.
const INSERTED: u16 = 0x1ca;
/// Beside a row that stands for a task of another plan: its row number there.
const ROW: u16 = 0xff;

#[derive(Default)]
pub struct Elsewhere {
    /// The tasks that stand for other plans, with the file if it is known.
    pub inserted: HashMap<i64, Option<String>>,
    /// The rows that stand for tasks of other plans, with the file and the row in it. They are no tasks of
    /// this plan.
    pub outside: HashMap<i64, Option<(String, u32)>>,
}

/// The path in a file's name as Windows writes it to a file (a "file moniker"): a short name of one byte a
/// letter and, after some empty bytes, the whole one of two bytes a letter, if it differs.
fn path(b: &[u8]) -> Option<String> {
    const HEAD: usize = 16;
    let short_length = u32_at(b, HEAD + 2)? as usize;
    let at = HEAD + 6;
    let short = b.get(at..at.checked_add(short_length)?)?;
    let long = || {
        let at = at + short_length + 24;
        let length = u32_at(b, at).filter(|n| *n > 0)? as usize;
        let length = (u32_at(b, at + 4)? as usize).min(length);
        Some(text(b.get(at + 10..(at + 10).checked_add(length)?)?.get(..length)?))
    };
    let short = || encoding_rs::WINDOWS_1252.decode(short.split(|b| *b == 0).next().unwrap_or_default()).0.into_owned();
    // A path of any length Windows allows.
    Some(long().unwrap_or_else(short)).filter(|p| !p.is_empty() && p.len() < 1 << 16)
}

/// The file of each task that has to do with one. The list begins with the place of each of its parts and
/// what it is; the parts of the first file are numbered from 0, those of the second from 64, and so on.
fn files(b: &[u8]) -> HashMap<i64, String> {
    let parts: Vec<(usize, u16)> = (0..u32_at(b, 4).unwrap_or(0).min(1 << 16) as usize)
        .map_while(|i| Some((usize::from(u16_at(b, 8 + 4 * i)?), u16_at(b, 10 + 4 * i)?)))
        .collect();
    let mut out = HashMap::new();
    for (i, (from, what)) in parts.iter().enumerate().filter(|(_, (_, what))| matches!(what % 64, 0x10 | 0x18)) {
        let to = parts.get(i + 1).map_or(b.len(), |p| p.0);
        let of_file = parts.iter().find(|p| p.1 == what / 64 * 64 + 0x20);
        let Some(path) = of_file.and_then(|p| path(b.get(p.0..)?)) else { continue };
        for task in b.get(*from..to).unwrap_or_default().as_chunks::<4>().0 {
            let task = i64::from(u32::from_le_bytes(*task));
            if task != 0 {
                out.entry(task).or_insert_with(|| path.clone());
            }
        }
    }
    out
}

pub fn read(c: &mut Container, list: &[u8]) -> Elsewhere {
    let mut out = Elsewhere::default();
    let files = files(list);
    for ((uid, field), value) in beside(c, "TBkndTask", &[INSERTED, ROW]) {
        let path = files.get(&uid).cloned();
        if field == INSERTED {
            out.inserted.insert(uid, path);
        } else {
            out.outside.insert(uid, path.zip(u32_at(&value, 0)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_files_that_lies_gives_nothing() {
        for b in [&[0xffu8; 300][..], &[0; 300], &[0x20; 300], &[]] {
            assert!(files(b).is_empty());
        }
        assert_eq!((path(&[0xff; 60]), path(&[0; 60]), path(&[])), (None, None, None));
    }
}
