//! What stands where in a record, and how a value is written there.

use super::{not_yet, WriteError};
use crate::container::{f64_at, u16_at, u32_at};
use crate::package::{Row, Table};
use crate::MppError;
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use core_model::Uid;
use std::collections::HashMap;

/// A field in a record: in the first or the second part of it, from which byte, and how long.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    second: bool,
    at: usize,
    size: usize,
}

/// Where the fields stand in the records, as the file itself says.
pub struct Fields(HashMap<u16, Place>);

impl Fields {
    pub fn read(list: &[u8]) -> Self {
        let (mut last, mut second, mut out) = (0, false, HashMap::new());
        for e in list.as_chunks::<28>().0 {
            let (Some(at), Some(0x0a), Some(field), Some(size)) =
                (u16_at(e, 4), u32_at(e, 8), u16_at(e, 12), u16_at(e, 22))
            else {
                continue;
            };
            // The list goes through the first part, then begins anew with the second.
            second |= at < last;
            last = at;
            out.insert(field, Place { second, at: at.into(), size: size.into() });
        }
        Self(out)
    }

    pub fn bytes<'a>(&self, row: &'a mut Row, field: u16, size: usize) -> Result<&'a mut [u8], WriteError> {
        let odd = || MppError::Damaged(format!("field {field:x} has no place in its records"));
        let p = self.0.get(&field).filter(|p| p.size == size).ok_or_else(odd)?;
        let data = if p.second { &mut row.data2 } else { &mut row.data };
        Ok(data.get_mut(p.at..p.at + p.size).ok_or_else(odd)?)
    }

    /// The place of a task's row among the others.
    pub fn order(&self, row: &Row) -> Option<f64> {
        let p = self.0.get(&super::field::ORDER)?;
        f64_at(if p.second { &row.data2 } else { &row.data }, p.at)
    }

    /// The outline level of a task.
    pub fn level(&self, row: &Row) -> Option<u32> {
        let p = self.0.get(&super::field::LEVEL)?;
        let data = if p.second { &row.data2 } else { &row.data };
        Some(u16::from_le_bytes(*data.get(p.at..)?.first_chunk()?).into())
    }

    pub fn put(&self, row: &mut Row, field: u16, value: &[u8]) -> Result<(), WriteError> {
        self.bytes(row, field, value.len())?.copy_from_slice(value);
        Ok(())
    }
}

/// One thing that a record says. A task is written as a list of these, the same ones in the same order for every
/// task, so that two lists show what is different.
#[derive(Debug, Clone, PartialEq)]
pub enum Put {
    /// A field of the record.
    Field(u16, Vec<u8>),
    /// Some bits of a field that holds many marks.
    Bits(u16, u32, u32),
    /// Some bits of a byte of the record's first or second entry in the lists.
    Mark(Half, usize, u8, u8),
    /// A value beside the record, or that there is none.
    Beside(u16, Option<Vec<u8>>),
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Half {
    First,
    Second,
}

impl Put {
    pub fn mark(half: Half, at: usize, bits: u8, on: bool) -> Self {
        Self::Mark(half, at, bits, if on { bits } else { 0 })
    }

    /// What stands in the record in its place.
    pub fn there(&self, table: &mut Table, fields: &Fields, row: usize, uid: Uid) -> Result<Self, WriteError> {
        let r = &mut table.rows[row];
        Ok(match self {
            Self::Field(f, v) => Self::Field(*f, fields.bytes(r, *f, v.len())?.to_vec()),
            Self::Bits(f, which, _) => Self::Bits(*f, *which, u32_at(fields.bytes(r, *f, 4)?, 0).unwrap_or(0) & which),
            Self::Mark(half, at, bits, _) => {
                let entry = if *half == Half::First { &r.entry } else { &r.entry2 };
                Self::Mark(*half, *at, *bits, entry.get(*at).unwrap_or(&0) & bits)
            }
            Self::Beside(f, _) => Self::Beside(*f, table.get(uid, *f).map(<[u8]>::to_vec)),
        })
    }

    /// Whether the record says this. Of sixteen digits of a number the last does not count, nor do the bytes behind the end
    /// of a rate table.
    pub fn stands(&self, table: &mut Table, fields: &Fields, row: usize, uid: Uid) -> Result<bool, WriteError> {
        let there = self.there(table, fields, row, uid)?;
        let number = |b: &[u8]| Some(f64::from_le_bytes(b.try_into().ok()?));
        Ok(match (self, &there) {
            (Self::Field(_, a), Self::Field(_, b)) if a.len() == 8 => {
                number(a).zip(number(b)).is_some_and(|(a, b)| (a - b).abs() <= a.abs() * 1e-12)
            }
            // An amount of money, or work.
            (Self::Beside(_, Some(a)), Self::Beside(_, Some(b))) if a.len() == 8 && b.len() == 8 => {
                a == b || number(a).zip(number(b)).is_some_and(|(a, b)| (a - b).abs() <= a.abs() * 1e-9)
            }
            (Self::Beside(_, Some(a)), Self::Beside(_, Some(b))) if super::people::same_work(a, b) => true,
            (Self::Beside(_, Some(a)), Self::Beside(_, Some(b))) if a.get(2..6) == Some(&[4, 0, 16, 0]) => b.starts_with(a),
            _ => there == *self,
        })
    }

    /// Puts it in the record at `row` of a table, whose values beside it go by `uid`.
    pub fn apply(&self, table: &mut Table, fields: &Fields, row: usize, uid: Uid) -> Result<(), WriteError> {
        let r = &mut table.rows[row];
        match self {
            Self::Field(field, value) => fields.put(r, *field, value)?,
            Self::Bits(field, which, value) => {
                let b = fields.bytes(r, *field, 4)?;
                let old = u32_at(b, 0).unwrap_or(0);
                b.copy_from_slice(&(old & !which | value).to_le_bytes());
            }
            Self::Mark(half, at, bits, value) => {
                let entry = if *half == Half::First { &mut r.entry } else { &mut r.entry2 };
                if let Some(b) = entry.get_mut(*at) {
                    *b = *b & !bits | value;
                }
            }
            Self::Beside(field, Some(value)) => table.set(uid, *field, value.clone()),
            Self::Beside(field, None) => table.unset(uid, *field),
        }
        Ok(())
    }
}

/// Puts what `now` says and `was` does not in a record. Without a `was`, all of it.
pub fn apply(
    was: Option<&[Put]>,
    now: &[Put],
    table: &mut Table,
    fields: &Fields,
    row: usize,
    uid: Uid,
) -> Result<bool, WriteError> {
    let mut any = false;
    for (i, put) in now.iter().enumerate() {
        if was.and_then(|w| w.get(i)) != Some(put) {
            put.apply(table, fields, row, uid)?;
            any = true;
        }
    }
    Ok(any)
}

/// Puts all of the fields `dates` in a record if `now` says another one of them than `was`: those that stand there may be ones
/// that Microsoft Project came to in another way, and half of each would be nobody's.
pub fn all_dates(
    was: Option<&[Put]>,
    now: &[Put],
    dates: &[u16],
    table: &mut Table,
    fields: &Fields,
    row: usize,
) -> Result<(), WriteError> {
    let is_date = |p: &&Put| matches!(p, Put::Field(f, _) if dates.contains(f));
    if was.is_none_or(|w| w.iter().filter(is_date).ne(now.iter().filter(is_date))) {
        now.iter().filter(is_date).try_for_each(|p| p.apply(table, fields, row, 0))?;
    }
    Ok(())
}

/// A day as the files count them, from 1984 to 2149.
pub fn day_number(d: NaiveDate) -> Option<u16> {
    let first = NaiveDate::from_ymd_opt(1983, 12, 31)?;
    u16::try_from((d - first).num_days()).ok().filter(|day| *day != u16::MAX)
}

pub fn date(d: Option<NaiveDateTime>) -> Vec<u8> {
    let day = d.and_then(|d| day_number(d.date()));
    let Some((d, day)) = d.zip(day) else {
        return vec![0xff; 4];
    };
    let [a, b] = ((d.hour() * 600 + d.minute() * 10 + d.second() / 6) as u16).to_le_bytes();
    let [e, f] = day.to_le_bytes();
    vec![a, b, e, f]
}

/// Whether a file can hold a date: from 1984 to 2149. Its very first day stands for no date.
pub fn fits(d: NaiveDateTime) -> bool {
    // The two bytes of a day would do until 2163, but Microsoft Project has no later dates.
    day_number(d.date()).is_some_and(|n| n > 1) && d.year() <= 2149
}

/// Minutes, in the tenths of a minute that the files count in.
pub fn tenths(minutes: i64) -> Result<Vec<u8>, WriteError> {
    match minutes.checked_mul(10).and_then(|t| i32::try_from(t).ok()) {
        Some(t) => Ok(t.to_le_bytes().into()),
        None => not_yet("a length of more than 400 years"),
    }
}

pub fn text(t: &str) -> Vec<u8> {
    t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

pub fn hex(t: &str) -> Vec<u8> {
    t.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|b| u8::from_str_radix(std::str::from_utf8(b).ok()?, 16).ok())
        .collect()
}

pub fn new_id() -> [u8; 16] {
    use std::hash::{BuildHasher, RandomState};
    let half = || RandomState::new().hash_one(0u8).to_le_bytes();
    let [a, b] = [half(), half()];
    let mut out = [0; 16];
    out[..8].copy_from_slice(&a);
    out[8..].copy_from_slice(&b);
    *uuid::Builder::from_random_bytes(out).as_uuid().as_bytes()
}
