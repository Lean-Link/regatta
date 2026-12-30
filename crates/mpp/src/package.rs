//! An `.mpp` taken apart and put together again: every storage and stream of the compound file, and the tables
//! in them with their records and values.

use crate::container::{properties, records, u16_at, u32_at, HEAD, PLAN};
use crate::MppError;
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::path::PathBuf;

struct Part {
    path: PathBuf,
    /// None for a storage, which holds other parts.
    data: Option<Vec<u8>>,
    class: [u8; 16],
    state: u32,
    created: std::time::SystemTime,
    modified: std::time::SystemTime,
}

pub struct Package {
    version: cfb::Version,
    parts: Vec<Part>,
}

fn broken(e: std::io::Error) -> MppError {
    MppError::Damaged(format!("its container cannot be read ({e})"))
}

impl Package {
    pub fn open(bytes: &[u8]) -> Result<Self, MppError> {
        let mut file = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(broken)?;
        let entries: Vec<cfb::Entry> = file.walk().collect();
        // All streams together cannot be larger than the file they are in.
        let mut room = bytes.len() as u64;
        let mut parts = vec![];
        for e in entries {
            let mut data = None;
            if e.is_stream() {
                room = room.checked_sub(e.len()).ok_or_else(|| MppError::Damaged("its streams overlap".into()))?;
                let mut read = vec![];
                file.open_stream(e.path()).map_err(broken)?.read_to_end(&mut read).map_err(broken)?;
                data = Some(read);
            }
            let (class, state) = (*e.clsid().as_bytes(), e.state_bits());
            parts.push(Part { path: e.path().into(), data, class, state, created: e.created(), modified: e.modified() });
        }
        Ok(Self { version: file.version(), parts })
    }

    /// The file, put together anew. Every stream has the bytes it is given; where they stand in the file is
    /// for the container to say.
    pub fn bytes(&self) -> std::io::Result<Vec<u8>> {
        let mut file = cfb::CompoundFile::create_with_version(self.version, Cursor::new(vec![]))?;
        for p in &self.parts {
            match &p.data {
                Some(data) => file.create_new_stream(&p.path)?.write_all(data)?,
                None => {
                    if p.path.parent().is_some() {
                        file.create_storage(&p.path)?;
                        file.set_created_time(&p.path, p.created)?;
                    }
                    file.set_storage_clsid(&p.path, uuid::Uuid::from_bytes(p.class))?;
                    file.set_modified_time(&p.path, p.modified)?;
                }
            }
            if p.state != 0 {
                file.set_state_bits(&p.path, p.state)?;
            }
        }
        file.flush()?;
        Ok(file.into_inner().into_inner())
    }

    /// A stream of the plan, such as `TBkndTask/FixedData`.
    pub fn plan(&self, name: &str) -> &[u8] {
        let path = PathBuf::from(format!("{PLAN}/{name}"));
        self.parts.iter().find(|p| p.path == path).and_then(|p| p.data.as_deref()).unwrap_or_default()
    }

    /// A stream that every document of Windows may have, such as `SummaryInformation`.
    pub fn document(&self, name: &str) -> &[u8] {
        let path = PathBuf::from(format!("/\u{5}{name}"));
        self.parts.iter().find(|p| p.path == path).and_then(|p| p.data.as_deref()).unwrap_or_default()
    }

    pub fn put_document(&mut self, name: &str, data: Vec<u8>) -> Result<(), MppError> {
        let path = PathBuf::from(format!("/\u{5}{name}"));
        let part = self.parts.iter_mut().find(|p| p.path == path && p.data.is_some());
        part.ok_or_else(|| MppError::Damaged(format!("it has no {name}")))?.data = Some(data);
        Ok(())
    }

    /// Puts bytes in the place of as many others, wherever those stand.
    pub fn replace_everywhere(&mut self, from: &[u8], to: &[u8]) {
        debug_assert_eq!(from.len(), to.len());
        for data in self.parts.iter_mut().filter_map(|p| p.data.as_mut()) {
            let mut at = 0;
            while at + from.len() <= data.len() {
                if data[at..].starts_with(from) {
                    data[at..at + from.len()].copy_from_slice(to);
                    at += from.len();
                } else {
                    at += 1;
                }
            }
        }
    }

    #[cfg(test)]
    pub fn holds(&self, bytes: &[u8]) -> bool {
        self.parts.iter().filter_map(|p| p.data.as_ref()).any(|d| d.windows(bytes.len()).any(|w| w == bytes))
    }

    /// A stream by its whole path, to be changed.
    #[cfg(test)]
    pub fn stream_mut(&mut self, path: &str) -> &mut Vec<u8> {
        let path = PathBuf::from(path);
        self.parts.iter_mut().find(|p| p.path == path).and_then(|p| p.data.as_mut()).unwrap()
    }

    /// The streams in a storage, to be changed.
    #[cfg(test)]
    pub fn streams_in<'a>(&'a mut self, storage: &'a str) -> impl Iterator<Item = &'a mut Vec<u8>> {
        self.parts.iter_mut().filter(move |p| p.path.starts_with(storage)).filter_map(|p| p.data.as_mut())
    }

    /// Whether the same streams with the same bytes are in another.
    #[cfg(test)]
    pub fn same(&self, other: &Self) -> bool {
        let all = |p: &Self| p.parts.iter().map(|p| (p.path.clone(), p.data.clone())).collect::<HashMap<_, _>>();
        all(self) == all(other)
    }

    pub fn put(&mut self, name: &str, data: Vec<u8>) -> Result<(), MppError> {
        let path = PathBuf::from(format!("{PLAN}/{name}"));
        let part = self.parts.iter_mut().find(|p| p.path == path && p.data.is_some());
        // Many files leave out a table that has nothing in it.
        if part.is_none() && data.is_empty() {
            return Ok(());
        }
        part.ok_or_else(|| MppError::Damaged(format!("it has no {name}")))?.data = Some(data);
        Ok(())
    }

    /// Takes a stream away, as many files do without some; gives what was in it.
    #[cfg(test)]
    pub fn leave_out(&mut self, name: &str) -> Vec<u8> {
        let path = PathBuf::from(format!("{PLAN}/{name}"));
        let at = self.parts.iter().position(|p| p.path == path).unwrap();
        self.parts.remove(at).data.unwrap()
    }

    /// Gives an entry of the plan's list of properties a value as long as the one it has.
    pub fn set_property(&mut self, key: u32, value: &[u8]) -> Result<(), MppError> {
        let mut list = self.plan("Props").to_vec();
        let from = properties(&list).get(&key).filter(|v| v.len() == value.len()).map(|v| v.as_ptr() as usize - list.as_ptr() as usize);
        let from = from.ok_or_else(|| MppError::Damaged(format!("its property {key:x} is not there")))?;
        list[from..from + value.len()].copy_from_slice(value);
        self.put("Props", list)
    }

    /// Puts another value, which may be longer or shorter, in place of one that is there.
    pub fn replace_property(&mut self, key: u32, value: &[u8]) -> Result<(), MppError> {
        self.replace_property_of("Props", key, value)
    }

    /// The same in the properties of a table, such as `TBkndTask/Props`.
    pub fn replace_property_of(&mut self, props: &str, key: u32, value: &[u8]) -> Result<(), MppError> {
        let mut list = self.plan(props).to_vec();
        let there = properties(&list).get(&key).map(|v| (v.as_ptr() as usize - list.as_ptr() as usize, v.len()));
        let (from, length) = there.ok_or_else(|| MppError::Damaged(format!("its property {key:x} is not there")))?;
        let to = (from + length.next_multiple_of(2)).min(list.len());
        let mut new = value.to_vec();
        new.resize(value.len().next_multiple_of(2), 0);
        list.splice(from..to, new);
        let long = |n: usize| u32::try_from(n).map(u32::to_le_bytes).map_err(|_| MppError::Damaged("it is too large".into()));
        list[from - 12..from - 8].copy_from_slice(&long(value.len())?);
        // How long all of it is stands at the front, twice.
        let all = long(list.len() - 4)?;
        list[..4].copy_from_slice(&all);
        list[4..8].copy_from_slice(&all);
        self.put(props, list)
    }

    pub fn property(&self, key: u32) -> Vec<u8> {
        self.property_of("Props", key)
    }

    pub fn property_of(&self, props: &str, key: u32) -> Vec<u8> {
        properties(self.plan(props)).get(&key).map(|v| v.to_vec()).unwrap_or_default()
    }
}

/// A record of a table: its entries in the two lists, and its data in both.
#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub entry: Vec<u8>,
    pub data: Vec<u8>,
    pub entry2: Vec<u8>,
    pub data2: Vec<u8>,
}

/// A value kept beside the records.
#[derive(Clone, PartialEq, Debug)]
pub struct Value {
    pub uid: u32,
    pub field: u16,
    kind: u16,
    pub data: Vec<u8>,
}

/// One of the plan's tables, such as the tasks.
pub struct Table {
    name: &'static str,
    /// Its number among the plan's properties, where the sizes of all tables stand.
    number: u32,
    /// The mark of its fields.
    kind: u16,
    heads: [Vec<u8>; 3],
    pub rows: Vec<Row>,
    /// In the order in which their bytes stand.
    pub values: Vec<Value>,
    places: HashMap<(u32, u16), usize>,
}

/// The entries of the plan's properties about table n: how many records, how many bytes of values, how many
/// records that were deleted.
const COUNT: u32 = 0x0100_0000;
const VALUES: u32 = 0x0001_0000;
const DELETED: u32 = 0x0080_0000;

impl Table {
    pub const TASKS: (&'static str, u32, u16) = ("TBkndTask", 1, 0x0b40);
    pub const RESOURCES: (&'static str, u32, u16) = ("TBkndRsc", 2, 0x0c40);
    pub const CALENDARS: (&'static str, u32, u16) = ("TBkndCal", 3, 0x0d40);
    pub const ASSIGNMENTS: (&'static str, u32, u16) = ("TBkndAssn", 4, 0x0f40);
    pub const LINKS: (&'static str, u32, u16) = ("TBkndCons", 5, 0x1640);
    /// The values of the lists that custom fields take theirs from.
    pub const LIST_VALUES: (&'static str, u32, u16) = ("TBkndOutlCode", 8, 0x1640);

    pub fn read(p: &Package, (name, number, kind): (&'static str, u32, u16)) -> Result<Self, MppError> {
        let odd = |what: &str| MppError::Damaged(format!("the {what} of {name} do not fit"));
        let size = |key: u32| u32_at(&p.property(key | number), 0).unwrap_or(0) as usize;
        let halves = [("Fixed", size(0x0040_0000)), ("Fixed2", size(0x0004_0000))].map(|(part, size)| {
            let (list, meta) = (format!("{name}/{part}Meta"), p.plan(&format!("{name}/{part}Meta")));
            let data = p.plan(&format!("{name}/{part}Data"));
            // A record may be followed by the place of one that is gone; the first ones, and those of empty
            // rows of the sheet, are short.
            let row = |r: crate::container::Record| {
                let size = if part == "Fixed" && r.flags & 4 != 0 { 16 } else { size };
                (r.entry.to_vec(), data[r.at.start..r.at.end.min(r.at.start.saturating_add(size))].to_vec())
            };
            (records(&list, meta, data).map(row).collect::<Vec<_>>(), u32_at(meta, 8).unwrap_or(0) as usize)
        });
        let [(first, count), (second, count2)] = halves;
        if count != count2 || first.len() != count || second.len() != count {
            return Err(odd("records"));
        }
        let rows = first.into_iter().zip(second);
        let rows = rows.map(|((entry, data), (entry2, data2))| Row { entry, data, entry2, data2 }).collect();

        let (list, data) = (p.plan(&format!("{name}/VarMeta")), p.plan(&format!("{name}/Var2Data")));
        let count = u32_at(list, 8).unwrap_or(0) as usize;
        let mut items: Vec<&[u8; 12]> = list.get(24..).unwrap_or_default().as_chunks::<12>().0.iter().take(count).collect();
        items.sort_by_key(|i| u32_at(*i, 4));
        let (mut values, mut end) = (vec![], 0);
        for i in items {
            let (at, length) = u32_at(i, 4).and_then(|at| Some((at as usize, u32_at(data, at as usize)? as usize))).ok_or_else(|| odd("values"))?;
            // Two that share their bytes would each become a value of its own, and the file could grow without end.
            let value = (at >= end).then(|| data.get(at + 4..(at + 4).checked_add(length)?)).flatten().ok_or_else(|| odd("values"))?;
            end = at + 4 + length;
            let (Some(uid), Some(field), Some(kind)) = (u32_at(i, 0), u16_at(i, 8), u16_at(i, 10)) else { continue };
            values.push(Value { uid, field, kind, data: value.to_vec() });
        }
        let head = |part: &str, n: usize| p.plan(&format!("{name}/{part}")).get(..n).map(<[u8]>::to_vec).ok_or_else(|| odd("lists"));
        Ok(Self { name, number, kind, heads: [head("FixedMeta", HEAD)?, head("Fixed2Meta", HEAD)?, head("VarMeta", 24)?], rows, values, places: HashMap::new() })
    }

    /// Where the values stand among `values`. Made anew after some were taken out.
    fn place(&mut self, uid: u32, field: u16) -> Option<usize> {
        if self.places.len() != self.values.len() {
            self.places = self.values.iter().enumerate().map(|(i, v)| ((v.uid, v.field), i)).collect();
        }
        self.places.get(&(uid, field)).copied()
    }

    pub fn get(&mut self, uid: u32, field: u16) -> Option<&[u8]> {
        self.place(uid, field).map(|i| self.values[i].data.as_slice())
    }

    /// Puts a value in: over the one there is, or after all others.
    pub fn set(&mut self, uid: u32, field: u16, data: Vec<u8>) {
        match self.place(uid, field) {
            Some(i) => self.values[i].data = data,
            None => {
                self.places.insert((uid, field), self.values.len());
                self.values.push(Value { uid, field, kind: self.kind, data });
            }
        }
    }

    pub fn unset(&mut self, uid: u32, field: u16) {
        let Some(i) = self.place(uid, field) else { return };
        self.values.swap_remove(i);
        self.places.remove(&(uid, field));
        if let Some(moved) = self.values.get(i) {
            self.places.insert((moved.uid, moved.field), i);
        }
    }

    /// Gives the values of one thing to another number.
    pub fn renumber(&mut self, uid: u32, new: u32) {
        self.values.iter_mut().filter(|v| v.uid == uid).for_each(|v| v.uid = new);
        self.places.clear();
    }

    pub fn take_out(&mut self, gone: impl Fn(&Value) -> bool) {
        self.values.retain(|v| !gone(v));
        self.places.clear();
    }

    /// Writes the table into the package. Records that were deleted in Microsoft Project, and that it keeps empty
    /// until the file is opened again, are left out.
    pub fn write(mut self, p: &mut Package) -> Result<(), MppError> {
        let long = |n: usize| u32::try_from(n).map(u32::to_le_bytes).map_err(|_| MppError::Damaged("it is too large".into()));
        self.rows.retain(|r| u32_at(&r.entry, 0).is_some_and(|flags| flags & 2 == 0));
        let count = long(self.rows.len())?;
        // A record says how many values are kept beside it.
        let uid_at = match self.number {
            1 | 2 | 8 => Some(4),
            3 => Some(8),
            4 => Some(0),
            _ => None,
        };
        if let Some(at) = uid_at {
            let mut beside: HashMap<u32, u16> = HashMap::new();
            self.values.iter().for_each(|v| *beside.entry(v.uid).or_default() += 1);
            for r in self.rows.iter_mut().filter(|r| u32_at(&r.entry, 0).is_some_and(|flags| flags & 6 == 0)) {
                let count = u32_at(&r.data, at).and_then(|uid| beside.get(&uid)).copied().unwrap_or(0);
                r.entry[2..4].copy_from_slice(&count.to_le_bytes());
            }
        }
        let mut streams = [vec![], vec![], vec![], vec![]];
        for r in &mut self.rows {
            for (half, (entry, data)) in [(&mut r.entry, &r.data), (&mut r.entry2, &r.data2)].into_iter().enumerate() {
                entry[4..8].copy_from_slice(&long(streams[half * 2 + 1].len())?);
                streams[half * 2].extend_from_slice(entry);
                streams[half * 2 + 1].extend_from_slice(data);
            }
        }
        let [mut meta, mut meta2, mut var] = self.heads;
        let [entries, data, entries2, data2] = streams;
        meta[4..8].copy_from_slice(&4u32.to_le_bytes());
        for (head, data) in [(&mut meta, &data), (&mut meta2, &data2)] {
            head[8..12].copy_from_slice(&count);
            head[12..16].copy_from_slice(&long(data.len())?);
        }
        meta.extend(entries);
        meta2.extend(entries2);

        let (mut list, mut values) = (vec![], vec![]);
        for v in &self.values {
            list.push((v.uid, v.field, v.kind, long(values.len())?));
            values.extend(long(v.data.len())?);
            values.extend_from_slice(&v.data);
        }
        list.sort_by_key(|(uid, field, ..)| (*uid, *field));
        var[8..12].copy_from_slice(&long(list.len())?);
        var[20..24].copy_from_slice(&long(values.len())?);
        for (uid, field, kind, at) in list {
            var.extend(uid.to_le_bytes());
            var.extend(at);
            var.extend(field.to_le_bytes());
            var.extend(kind.to_le_bytes());
        }
        p.set_property(COUNT | self.number, &count)?;
        p.set_property(VALUES | self.number, &long(values.len())?)?;
        p.set_property(DELETED | self.number, &[0; 4])?;
        for (part, bytes) in
            [("FixedMeta", meta), ("FixedData", data), ("Fixed2Meta", meta2), ("Fixed2Data", data2), ("VarMeta", var), ("Var2Data", values)]
        {
            p.put(&format!("{}/{part}", self.name), bytes)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every test plan, taken apart to its records and values and put together again, has the same streams
    /// with the same bytes, and the same plan in it.
    #[test]
    fn a_file_taken_apart_and_put_together_is_the_same() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/mpp");
        let mut files = 0;
        for file in std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|e| e == "mpp")) {
            // Files with a history: their leftovers and gaps are not written again.
            let name = file.file_stem().unwrap().to_string_lossy();
            if name.starts_with("opx-worn-") || name == "opx-custom-listed" {
                continue;
            }
            let original = std::fs::read(&file).unwrap();
            let mut p = Package::open(&original).unwrap();
            for table in [Table::TASKS, Table::RESOURCES, Table::CALENDARS, Table::ASSIGNMENTS, Table::LINKS, Table::LIST_VALUES] {
                Table::read(&p, table).unwrap().write(&mut p).unwrap();
            }
            let again = Package::open(&p.bytes().unwrap()).unwrap();
            let first = Package::open(&original).unwrap();
            assert_eq!(first.parts.len(), again.parts.len());
            for (a, b) in first.parts.iter().zip(&again.parts) {
                assert_eq!((&a.path, a.class, a.state, a.modified), (&b.path, b.class, b.state, b.modified), "{file:?}");
                // Marks of deleted records are gone, and nothing else.
                let same = a.data == b.data || [1, 2, 3, 4, 5, 8].iter().any(|n| first.property(DELETED | n) != [0; 4]);
                assert!(same, "{file:?} {:?}", a.path);
            }
            files += 1;
        }
        assert!(files >= 60);
    }
}
