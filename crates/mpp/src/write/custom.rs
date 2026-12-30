//! Custom fields: what tasks and resources have in them, and what the plan says about the fields themselves: their names,
//! formulas and lists of values, how summary tasks are worked out, and pictures. `described` says where it all stands.

use super::put::{self, date, fits, new_id, tenths, text, Half, Put};
use super::{not_yet, Tables, WriteError};
use crate::container::u32_at;
use crate::described::{self, guid, Guid, DESCRIPTION, FIELDS, LISTS, PLACE, RULES, VALUE};
use crate::package::{Package, Row, Table};
use crate::MppError;
use core_model::{custom, CustomField, CustomValue, FieldKey, FieldKind, FieldOwner, ListItem, Project};
use exchange::{fields, units};
use std::collections::{HashMap, HashSet};

/// In the properties of the plan: which custom field of an assignment goes with each field that a task has a value in.
const PARTNERS: u32 = 0x0240_13c5;
/// Microsoft Project lets nobody type more than this.
const LONGEST_NAME: usize = 50;
const LONGEST_TEXT: usize = 255;
/// The largest number, amount and length that it took when they were tried; it refuses those of not much more.
const LARGEST: f64 = 99_999_999_999_999.0;
const DEAREST: f64 = 100_000_000_000.0;
const LONGEST: i64 = 3600 * 9600;

/// The number of the field that holds the unit of a duration.
fn unit_of(owner: FieldOwner, key: FieldKey) -> u16 {
    let n = u16::from(key.number);
    match (owner, n) {
        (FieldOwner::Task, 1..=3) => 0xb6 + n,
        (FieldOwner::Task, _) => 0x14d + n,
        (FieldOwner::Resource, 1..=3) => 0x77 + n,
        (FieldOwner::Resource, _) => 0xf1 + n,
    }
}

/// The mark that says that a record has a value in a field. They stand in the order of the fields' numbers, which has gaps.
fn mark(owner: FieldOwner, field: u16) -> usize {
    let runs: &[(u16, usize)] = match owner {
        FieldOwner::Task => &[(0x33, 109), (0x48, 129), (0x57, 139), (0x67, 144), (0xb7, 157), (0x102, 167)],
        FieldOwner::Resource => &[(0x08, 50), (0x1e, 54), (0x61, 65), (0xa6, 106)],
    };
    let run = runs.iter().rev().find(|(first, _)| *first <= field);
    run.map_or(0, |(first, at)| at + usize::from(field - first))
}

/// A value as a list of values or a rule for pictures holds it.
fn bytes(kind: FieldKind, value: &CustomValue) -> Result<Vec<u8>, WriteError> {
    Ok(match value {
        CustomValue::Text(t) => text(t),
        CustomValue::Number(n) if kind == FieldKind::Cost => (n * 100.0).to_le_bytes().into(),
        CustomValue::Number(n) => n.to_le_bytes().into(),
        CustomValue::Date(d) => date(Some(*d)),
        CustomValue::Flag(on) => vec![(*on).into(), 0],
        CustomValue::Duration(d) => {
            let unit = units::duration_format(d.unit, d.elapsed, d.estimated) as u16;
            [tenths(d.minutes)?, unit.to_le_bytes().into()].concat()
        }
    })
}

/// What a record says about one of its custom fields.
pub fn value(owner: FieldOwner, key: FieldKey, value: Option<&CustomValue>) -> Result<Vec<Put>, WriteError> {
    let value = value.filter(|v| !v.is_blank());
    let field = fields::id(owner, key) as u16;
    let bit = |half, n: usize| Put::mark(half, 8 + n / 8, 1 << (n % 8), value.is_some());
    let mut out = vec![bit(Half::First, mark(owner, field))];
    let mut held = value.map(|v| bytes(key.kind, v)).transpose()?;
    match key.kind {
        // The first flag stands there more than once.
        FieldKind::Flag if key.number == 1 => match owner {
            FieldOwner::Task => out.extend([191, 431].map(|n| bit(Half::Second, n))),
            FieldOwner::Resource => out.push(bit(Half::Second, 74)),
        },
        FieldKind::Flag => {}
        FieldKind::Duration => {
            let unit = held.as_mut().map(|b| b.split_off(4));
            let of_unit = unit_of(owner, key);
            out.extend([bit(Half::First, mark(owner, of_unit)), Put::Beside(field, held), Put::Beside(of_unit, unit)]);
        }
        _ => out.push(Put::Beside(field, held)),
    }
    Ok(out)
}

/// The fields of a plan that a formula works out. A file has no values for those.
pub fn worked_out(p: &Project) -> HashSet<(FieldOwner, FieldKey)> {
    p.properties.custom_fields.iter().filter(|f| f.formula.is_some()).map(|f| (f.owner, f.key)).collect()
}

/// A value of a list, with its number and its id in the file.
type Choice = (CustomValue, u32, Guid);

/// The values of the lists that are in use, by field.
#[derive(Default)]
pub struct Choices(HashMap<(FieldOwner, FieldKey), Vec<Choice>>);

impl Choices {
    /// What a record says about a field, which for one with a list is which of its values it is.
    pub fn puts(&self, owner: FieldOwner, key: FieldKey, v: Option<&CustomValue>) -> Result<Vec<Put>, WriteError> {
        let mut puts = value(owner, key, v)?;
        let (Some(list), Some(v)) = (self.0.get(&(owner, key)), v.filter(|v| !v.is_blank())) else { return Ok(puts) };
        let Some((_, number, id)) = list.iter().find(|(x, ..)| custom::same(x, v)) else {
            return not_yet(format!("a value of {} that its list does not have", key.label()));
        };
        let field = fields::id(owner, key) as u16;
        for p in &mut puts {
            match p {
                Put::Beside(f, Some(b)) if *f == field => *b = described::pick(*number, *id),
                _ => {}
            }
        }
        Ok(puts)
    }
}

/// Puts the lists of a plan in the form that Microsoft Project has them in: a list that takes other values too holds every
/// one that somebody has typed, and a value is spelled as its list has it. Gives the fields whose lists grew by that, and
/// by how much.
fn with_all_used(p: &mut Project) -> Vec<(FieldOwner, FieldKey, usize)> {
    let mut grown = vec![];
    let listed: Vec<usize> = (0..p.properties.custom_fields.len()).filter(|i| !p.properties.custom_fields[*i].list.is_empty()).collect();
    for i in listed {
        let f = &mut p.properties.custom_fields[i];
        let (owner, key, before) = (f.owner, f.key, f.list.len());
        let mut values: Vec<&mut CustomValue> = match owner {
            FieldOwner::Task => p.tasks.iter_mut().filter_map(|t| t.custom.get_mut(&key)).collect(),
            FieldOwner::Resource => p.resources.iter_mut().filter_map(|r| r.custom.get_mut(&key)).collect(),
        };
        for v in &mut values {
            match f.list.iter().find(|i| custom::same(&i.value, v)) {
                Some(item) => **v = item.value.clone(),
                None if f.allow_other => f.list.push(ListItem { value: v.clone(), description: String::new() }),
                None => {}
            }
        }
        if f.list.len() > before {
            grown.push((owner, key, f.list.len() - before));
        }
    }
    grown
}

/// The values of one task or resource that stand in a file.
pub struct Held<'a>(pub &'a custom::CustomValues, pub &'a HashSet<(FieldOwner, FieldKey)>);

impl Held<'_> {
    fn get(&self, owner: FieldOwner, key: FieldKey) -> Option<&CustomValue> {
        self.0.get(&key).filter(|_| !self.1.contains(&(owner, key)))
    }

    /// What is to be written where `was` stands, and the fields that get a value. Those in `anew` are written in any case.
    fn changes(
        &self,
        was: Option<&Held>,
        owner: FieldOwner,
        choices: &Choices,
        anew: &HashSet<(FieldOwner, FieldKey)>,
    ) -> Result<(Vec<Put>, Vec<FieldKey>), WriteError> {
        let (mut puts, mut given) = (vec![], vec![]);
        for key in FieldKey::all() {
            let now = self.get(owner, key);
            let before = was.and_then(|w| w.get(owner, key));
            if before != now || now.is_some() && anew.contains(&(owner, key)) {
                puts.extend(choices.puts(owner, key, now)?);
                given.extend(now.map(|_| key));
            }
        }
        Ok((puts, given))
    }
}

/// Puts the custom fields of a plan in the form that a file has them in.
pub fn plain(p: &mut Project) {
    let round = |key: FieldKey, v: &mut CustomValue| match v {
        // Hundredths of an amount, with more digits behind them than anybody sees.
        CustomValue::Number(n) if key.kind == FieldKind::Cost => *n = super::money(*n),
        CustomValue::Date(d) => *d -= chrono::TimeDelta::seconds(chrono::Timelike::second(d).into()),
        _ => {}
    };
    let values = p.tasks.iter_mut().map(|t| &mut t.custom).chain(p.resources.iter_mut().map(|r| &mut r.custom));
    values.flatten().for_each(|(key, v)| round(*key, v));
    with_all_used(p);
    p.properties.custom_fields.retain(|f| !f.is_plain());
    p.properties.custom_fields.sort_by_key(|f| (f.owner, f.key));
    // A date in a formula may come back in other words.
    let words = |f: &CustomField| exchange::custom::formula_for_file(p, f.owner, f.formula.as_deref()?);
    let formulas: Vec<Option<String>> = p.properties.custom_fields.iter().map(words).collect();
    for (f, words) in p.properties.custom_fields.iter_mut().zip(formulas) {
        f.formula = words.or(f.formula.take());
        f.name = f.name.trim().to_owned();
        for i in &mut f.list {
            round(f.key, &mut i.value);
            i.description = i.description.trim().to_owned();
        }
        f.allow_other &= !f.list.is_empty();
        f.indicators.iter_mut().flat_map(|i| &mut i.values).for_each(|v| round(f.key, v));
    }
}

/// Why a value has no place in a file, if it has none.
fn odd(key: FieldKey, v: &CustomValue) -> Option<&'static str> {
    match v {
        CustomValue::Number(n) if key.kind == FieldKind::Cost && n.abs() > DEAREST => Some("an amount that is too large"),
        CustomValue::Text(t) if t.encode_utf16().count() > LONGEST_TEXT => Some("a text of more than 255 letters"),
        CustomValue::Text(t) if t.chars().any(char::is_control) => Some("a text of more than one line"),
        CustomValue::Date(d) if !fits(*d) => Some("a date before 1984 or after 2149"),
        CustomValue::Duration(d) if d.minutes.abs() > LONGEST => Some("a length that is too large"),
        CustomValue::Number(n) if n.is_nan() || n.abs() > LARGEST => Some("a number that is too large"),
        _ => None,
    }
}

/// What the first thing is about the custom fields of a plan that a file has no place for.
pub fn unwritable(before: &Project, after: &Project) -> Option<String> {
    let was: HashMap<_, _> = before.tasks.iter().map(|t| (t.uid, &t.custom)).collect();
    let tasks = after.tasks.iter().map(|t| (FieldOwner::Task, &t.name, was.get(&t.uid).copied(), &t.custom));
    let was: HashMap<_, _> = before.resources.iter().map(|r| (r.uid, &r.custom)).collect();
    let people = after.resources.iter().map(|r| (FieldOwner::Resource, &r.name, was.get(&r.uid).copied(), &r.custom));
    let formulas = worked_out(after);
    for (owner, name, was, now) in tasks.chain(people) {
        for (key, v) in now.iter().filter(|(k, _)| !formulas.contains(&(owner, **k))) {
            if was.and_then(|w| w.get(key)) != Some(v) {
                if after.custom_field(owner, *key).is_some_and(|f| !f.allows(v)) {
                    return Some(format!("{} of '{name}', which is not in the list of that field", after.field_name(owner, *key)));
                }
                if let Some(why) = odd(*key, v) {
                    return Some(format!("{} of '{name}', {why}", after.field_name(owner, *key)));
                }
            }
        }
    }
    for f in after.properties.custom_fields.iter().filter(|f| before.custom_field(f.owner, f.key) != Some(f)) {
        let name = after.field_name(f.owner, f.key);
        if f.name.encode_utf16().count() > LONGEST_NAME {
            return Some(format!("the name '{name}', which has more than 50 letters"));
        }
        if !f.list.is_empty() && f.rollup.is_some() {
            return Some(format!("'{name}', which has a list of values and is rolled up: Microsoft Project has no field with both"));
        }
        if !f.list.is_empty() && f.key.kind == FieldKind::Flag {
            return Some(format!("the list of values of '{name}': Microsoft Project has none for a field of Yes and No"));
        }
        let words = f.list.iter().map(|i| CustomValue::Text(i.description.clone()));
        let values = f.list.iter().map(|i| i.value.clone()).chain(words).chain(f.indicators.iter().flat_map(|i| i.values.clone()));
        if let Some(why) = values.into_iter().find_map(|v| odd(f.key, &v)) {
            return Some(format!("the values that '{name}' is given, {why}"));
        }
        if f.formula.as_ref().is_some_and(|t| exchange::custom::formula_for_file(after, f.owner, t).is_none()) {
            return Some(format!("the formula of '{name}', which reads a field that has no number"));
        }
    }
    None
}

fn long(n: usize) -> Result<[u8; 4], MppError> {
    u32::try_from(n).map(u32::to_le_bytes).map_err(|_| MppError::Damaged("it is too large".into()))
}

/// The custom fields of tasks or of resources.
struct Owned {
    names: Vec<(u32, Vec<u8>)>,
    /// Two parts that are empty in every file seen so far.
    rest: Vec<u8>,
    /// 88 bytes for every field that somebody has used.
    entries: Vec<Vec<u8>>,
}

const ENTRY: usize = 88;
/// In such an entry: the assignments' field that goes with it, whether it has a formula or a list, and the id of its list.
const PARTNER: usize = 8;
const IN_USE: usize = 16;
const LIST: usize = 36;

impl Owned {
    fn read(b: &[u8]) -> Option<Self> {
        let first = u32_at(b, 0)? as usize;
        let part = b.get(4..first.checked_add(4)?)?;
        let mut names = vec![];
        for e in part.get(8..)?.as_chunks::<8>().0.iter().take(u32_at(part, 4)? as usize) {
            let name = part.get(u32_at(e, 4)? as usize..)?;
            let end = name.as_chunks::<2>().0.iter().position(|c| *c == [0, 0]).unwrap_or(name.len() / 2);
            names.push((u32_at(e, 0)?, name[..2 * end].to_vec()));
        }
        let mut at = first + 4;
        for _ in 0..2 {
            at = at.checked_add(4 + u32_at(b, at)? as usize)?;
        }
        let rest = b.get(first + 4..at)?.to_vec();
        let count = u32_at(b, at)? as usize;
        let entries = b.get(at + 8..)?.as_chunks::<ENTRY>().0.iter().take(count).map(|e| e.to_vec()).collect::<Vec<_>>();
        (entries.len() == count).then_some(Self { names, rest, entries })
    }

    fn bytes(&self) -> Result<Vec<u8>, MppError> {
        let head = 8 + 8 * self.names.len();
        let (mut list, mut words) = (vec![], vec![]);
        for (field, name) in &self.names {
            list.extend(field.to_le_bytes());
            list.extend(long(head + words.len())?);
            words.extend_from_slice(name);
            words.extend([0; 2]);
        }
        let first = long(head + words.len())?;
        let count = long(self.names.len())?;
        let size = long(ENTRY * self.entries.len())?;
        let entries = long(self.entries.len())?;
        Ok([&first[..], &first, &count, &list, &words, &self.rest, &entries, &size, &self.entries.concat()].concat())
    }

    fn name(&mut self, field: u32, name: &str) {
        self.names.retain(|(f, _)| *f != field);
        if !name.is_empty() {
            self.names.push((field, name.encode_utf16().flat_map(u16::to_le_bytes).collect()));
            self.names.sort_by_key(|(f, _)| *f);
        }
    }

    /// The entry of a field, made if there is none yet.
    fn entry(&mut self, owner: FieldOwner, key: FieldKey) -> &mut Vec<u8> {
        let field = fields::id(owner, key);
        let at = self.entries.iter().position(|e| u32_at(e, 0) >= Some(field)).unwrap_or(self.entries.len());
        if self.entries.get(at).and_then(|e| u32_at(e, 0)) != Some(field) {
            let (holds, kind): (u32, u32) = match key.kind {
                FieldKind::Cost => (5, 0),
                FieldKind::Date => (19, 1),
                FieldKind::Duration => (3, 2),
                FieldKind::Finish => (19, 3),
                FieldKind::Flag => (11, 4),
                FieldKind::Number => (5, 5),
                FieldKind::Start => (19, 6),
                FieldKind::Text => (8, 7),
            };
            let partner = if owner == FieldOwner::Resource { partner(owner, key) } else { u32::MAX };
            let mut e: Vec<u8> = [field, holds, partner, kind, 0].into_iter().flat_map(u32::to_le_bytes).collect();
            // The same id in every file: a first part of its own, then the number of the field.
            e.extend([0xb7, 0x39, 0, 0, 0xbe, 0x8b, 0xeb, 0x4c, 0x82, 0xc4, 0xfa, 0x8c]);
            e.extend(field.to_be_bytes());
            e.resize(ENTRY, 0);
            self.entries.insert(at, e);
        }
        &mut self.entries[at]
    }
}

/// The custom field of an assignment that takes over the value of a task's or a resource's field.
fn partner(owner: FieldOwner, key: FieldKey) -> u32 {
    let n = u32::from(key.number) - 1;
    match owner {
        FieldOwner::Task => {
            let first = match key.kind {
                FieldKind::Date => 0x00,
                FieldKind::Flag => 0x0a,
                FieldKind::Cost => 0x1e,
                FieldKind::Duration => 0x28,
                FieldKind::Finish => 0x32,
                FieldKind::Number => 0x3c,
                FieldKind::Start => 0x5a,
                FieldKind::Text => 0x64,
            };
            0x0f40_4000 + first + n
        }
        FieldOwner::Resource => {
            let field = fields::id(owner, key) & 0xffff;
            0x0f40_0000
                + match field {
                    ..=0x09 => field + 0x50,
                    0x0a..=0x20 => field + 0x3c,
                    0x21..=0x87 => field - 4,
                    _ => field - 7,
                }
        }
    }
}

/// The formula, the way to roll up and the pictures of a field: marks, then seven parts of which each says where it ends.
#[derive(Clone)]
struct Rule {
    marks: u32,
    second: [u8; 4],
    parts: [Vec<u8>; 7],
}

const FORMULA: usize = 0;
/// Of tasks, of summary tasks and of the plan itself.
const PICTURES: [usize; 3] = [4, 5, 6];
const SHOWS_PICTURES: u32 = 2;

impl Rule {
    fn new() -> Self {
        Self { marks: 0x0d, second: [0xff; 4], parts: Default::default() }
    }

    fn read(b: &[u8]) -> Option<Self> {
        let mut out = Self { marks: u32_at(b, 0)?, second: *b.get(4..)?.first_chunk()?, ..Self::new() };
        let mut from = 36;
        for (n, part) in out.parts.iter_mut().enumerate() {
            let to = u32_at(b, 8 + 4 * n)? as usize;
            *part = b.get(from..to)?.to_vec();
            from = to;
        }
        Some(out)
    }

    fn bytes(&self) -> Result<Vec<u8>, MppError> {
        let mut out = [&self.marks.to_le_bytes()[..], &self.second].concat();
        let mut end = 36;
        for part in &self.parts {
            end += part.len();
            out.extend(long(end)?);
        }
        out.extend(self.parts.concat());
        Ok(out)
    }

    fn formula(&self) -> bool {
        self.marks >> 16 == 1 && self.parts[FORMULA].iter().any(|b| *b != 0)
    }

    fn is_plain(&self) -> bool {
        self.marks & (0xffff_0000 | 0xe0 | SHOWS_PICTURES) == 0 && self.parts.iter().all(Vec::is_empty)
    }
}

/// What a file says about its custom fields.
pub struct Fields {
    tasks: Owned,
    people: Owned,
    /// Every list by its id, with what is said about its levels. One without levels belongs to a formula.
    lists: Vec<(Guid, Vec<u8>)>,
    rules: Vec<(u32, Rule)>,
    partners: Vec<u8>,
    values: Table,
}

/// Where a value of a list says its number, its kind, and its list.
const NUMBER_AT: usize = 4;
const LIST_AT: usize = 18;

impl Fields {
    pub fn read(file: &Package) -> Result<Self, WriteError> {
        let odd = |what: &str| MppError::Damaged(format!("the {what} of its custom fields do not fit"));
        let owned = |table: &str| match file.property_of(table, FIELDS) {
            b if b.is_empty() => not_yet("a change in the custom fields of a file that has no place for them"),
            b => Ok(Owned::read(&b).ok_or_else(|| odd("names"))?),
        };
        let b = file.property(LISTS);
        let mut lists = vec![];
        let mut at = 4;
        for _ in 0..u32_at(&b, 0).unwrap_or(0) {
            let (id, levels) = guid(&b, at).zip(u32_at(&b, at + 16)).ok_or_else(|| odd("lists"))?;
            let to = match levels {
                0 => Some(at + 20),
                _ => (levels as usize).checked_mul(12).and_then(|n| n.checked_add(at + 26)),
            };
            let said = to.and_then(|to| b.get(at + 16..to)).ok_or_else(|| odd("lists"))?;
            lists.push((id, said.to_vec()));
            at += 16 + said.len();
        }
        let b = file.property(RULES);
        let mut rules = vec![];
        for e in b.get(8..).unwrap_or_default().as_chunks::<8>().0.iter().take(u32_at(&b, 4).unwrap_or(0) as usize) {
            let rule = u32_at(e, 4).and_then(|at| Rule::read(b.get(at as usize..)?));
            rules.push(u32_at(e, 0).zip(rule).ok_or_else(|| odd("rules"))?);
        }
        Ok(Self {
            tasks: owned("TBkndTask/Props")?,
            people: owned("TBkndRsc/Props")?,
            lists,
            rules,
            partners: file.property(PARTNERS),
            values: Table::read(file, Table::LIST_VALUES)?,
        })
    }

    pub fn write(self, file: &mut Package) -> Result<(), WriteError> {
        let mut lists = long(self.lists.len())?.to_vec();
        self.lists.iter().for_each(|(id, said)| lists.extend([&id[..], said].concat()));
        let head = 8 + 8 * self.rules.len();
        let (mut list, mut blocks) = (vec![], vec![]);
        for (field, rule) in &self.rules {
            list.extend(field.to_le_bytes());
            list.extend(long(head + blocks.len())?);
            blocks.extend(rule.bytes()?);
        }
        let rules = [&long(head + blocks.len())?[..], &long(self.rules.len())?, &list, &blocks].concat();
        let plan = "Props";
        for (table, key, value) in [
            ("TBkndTask/Props", FIELDS, self.tasks.bytes()?),
            ("TBkndRsc/Props", FIELDS, self.people.bytes()?),
            (plan, LISTS, lists),
            (plan, RULES, rules),
            (plan, PARTNERS, self.partners),
        ] {
            if file.property_of(table, key) != value {
                file.replace_property_of(table, key, &value)?;
            }
        }
        Ok(self.values.write(file)?)
    }

    fn of(&mut self, owner: FieldOwner) -> &mut Owned {
        match owner {
            FieldOwner::Task => &mut self.tasks,
            FieldOwner::Resource => &mut self.people,
        }
    }

    fn rule(&self, field: u32) -> Option<&Rule> {
        self.rules.iter().find(|(f, _)| *f == field).map(|(_, r)| r)
    }

    /// The values of the lists of a plan, as `describe` left them.
    pub fn choices(&mut self, plan: &Project) -> Choices {
        let mut out = Choices::default();
        let mut rows: HashMap<Guid, Vec<(u32, Guid)>> = HashMap::new();
        for r in self.values.rows.iter().filter(|r| super::live(r)) {
            if let (Some(list), Some(number), Some(id)) = (guid(&r.data2, LIST_AT), u32_at(&r.data, NUMBER_AT), guid(&r.data2, 0)) {
                rows.entry(list).or_default().push((number, id));
            }
        }
        for f in plan.properties.custom_fields.iter().filter(|f| !f.list.is_empty()) {
            let field = fields::id(f.owner, f.key);
            let entry = self.of(f.owner).entries.iter().find(|e| u32_at(e, 0) == Some(field));
            let list = entry.and_then(|e| guid(e, LIST)).and_then(|id| rows.get(&id)).cloned().unwrap_or_default();
            let values = list.into_iter().filter_map(|(number, id)| {
                let b = self.values.get(number, VALUE)?;
                Some((described::value(f.key.kind, b)?, number, id))
            });
            let values = values.collect();
            out.0.insert((f.owner, f.key), values);
        }
        out
    }

    /// Says that tasks have values in a field.
    pub fn used(&mut self, key: FieldKey) {
        let (field, partner) = (fields::id(FieldOwner::Task, key), partner(FieldOwner::Task, key));
        let entry = self.tasks.entry(FieldOwner::Task, key);
        if u32_at(entry, PARTNER) == Some(u32::MAX) {
            entry[PARTNER..PARTNER + 4].copy_from_slice(&partner.to_le_bytes());
        }
        let known = self.partners.get(8..).unwrap_or_default().as_chunks::<8>().0.iter().any(|e| u32_at(e, 0) == Some(field));
        if let Some(count) = u32_at(&self.partners, 4).filter(|_| !known) {
            self.partners[4..8].copy_from_slice(&(count + 1).to_le_bytes());
            self.partners.extend([field, partner].map(u32::to_le_bytes).concat());
        }
    }

    /// Refuses a value for a field that the file works out in a way that the plan here does not have.
    pub fn free(&self, was: &Project, owner: FieldOwner, key: FieldKey) -> Result<(), WriteError> {
        let unread = self.rule(fields::id(owner, key)).is_some_and(Rule::formula)
            && was.custom_field(owner, key).is_none_or(|f| f.formula.is_none());
        match unread {
            true => not_yet(format!(
                "a change in '{}', which has a formula in the file that cannot be read here",
                was.field_name(owner, key)
            )),
            false => Ok(()),
        }
    }

    /// Makes the names, lists, formulas and pictures those of the plan as it is now.
    pub fn describe(&mut self, was: &Project, is: &Project) -> Result<(), WriteError> {
        for owner in [FieldOwner::Task, FieldOwner::Resource] {
            for key in FieldKey::all() {
                let of = |p: &Project| p.custom_field(owner, key).cloned().unwrap_or_else(|| CustomField::named(owner, key, ""));
                let (old, new) = (of(was), of(is));
                if old == new {
                    continue;
                }
                let field = fields::id(owner, key);
                if old.name.trim() != new.name.trim() {
                    self.of(owner).name(field, new.name.trim());
                }
                if (CustomField { name: String::new(), ..old.clone() }) == (CustomField { name: String::new(), ..new.clone() }) {
                    continue;
                }
                self.free(was, owner, key)?;
                if (&old.list, old.allow_other, old.formula.is_some()) != (&new.list, new.allow_other, new.formula.is_some()) {
                    self.choose(&old, &new)?;
                }
                self.work_out(&old, &new, is)?;
            }
        }
        Ok(())
    }

    /// Gives a field its list of values, or takes it away.
    fn choose(&mut self, old: &CustomField, new: &CustomField) -> Result<(), WriteError> {
        let (owner, key) = (new.owner, new.key);
        let field = fields::id(owner, key);
        let entry = self.of(owner).entry(owner, key).clone();
        let there = guid(&entry, LIST).filter(|id| *id != [0; 16]);
        let all = self.tasks.entries.iter().chain(&self.people.entries);
        let alone = !all.filter(|e| u32_at(e, 0) != Some(field)).any(|e| guid(e, LIST) == there);
        let had = !old.list.is_empty() || old.formula.is_some();
        let same_sort = old.list.is_empty() == new.list.is_empty() && had;
        let kept = there.filter(|_| alone && same_sort);
        if let Some(id) = there.filter(|_| alone && kept.is_none()) {
            self.lists.retain(|(l, _)| *l != id);
            self.fill(id, &CustomField::named(owner, key, ""))?;
        }
        let id = (!new.list.is_empty() || new.formula.is_some()).then(|| kept.unwrap_or_else(new_id));
        let entry = self.of(owner).entry(owner, key);
        entry[IN_USE..IN_USE + 4].copy_from_slice(&u32::from(id.is_some()).to_le_bytes());
        entry[LIST..LIST + 16].copy_from_slice(&id.unwrap_or_default());
        let Some(id) = id else { return Ok(()) };
        if !self.lists.iter().any(|(l, _)| *l == id) {
            let said = match (new.list.is_empty(), key.kind) {
                (true, _) => vec![0; 4],
                // One level, of values of this sort and any length.
                (false, kind) => {
                    let sort: u32 = match kind {
                        FieldKind::Text | FieldKind::Flag => 3,
                        FieldKind::Date | FieldKind::Start => 4,
                        FieldKind::Cost => 5,
                        FieldKind::Duration => 6,
                        FieldKind::Number => 7,
                        FieldKind::Finish => 9,
                    };
                    [&1u32.to_le_bytes()[..], &sort.to_le_bytes(), &[b'.', 0, 0, 0, 0, 0, 0, 0], &[5, 1, 0, 0, 0, 0]].concat()
                }
            };
            self.lists.push((id, said));
        }
        if let Some((_, said)) = self.lists.iter_mut().find(|(l, _)| *l == id).filter(|_| !new.list.is_empty()) {
            // The mark of a list that takes no other values stands six bytes before the end.
            let at = said.len().saturating_sub(6);
            if let Some(b) = said.get_mut(at) {
                *b = *b & !1 | u8::from(!new.allow_other);
            }
            self.fill(id, new)?;
        }
        Ok(())
    }

    /// Makes the values of a list those that the field has now. A value that stays keeps its number and its id.
    fn fill(&mut self, id: Guid, new: &CustomField) -> Result<(), WriteError> {
        let kind = new.key.kind;
        let in_list = |r: &Row| super::live(r) && guid(&r.data2, LIST_AT) == Some(id);
        let mut there = vec![];
        for i in 0..self.values.rows.len() {
            let row = &self.values.rows[i];
            if let Some(uid) = u32_at(&row.data, NUMBER_AT).filter(|_| in_list(row)) {
                let order = u32_at(&row.data, 0).unwrap_or(0);
                let held = self.values.get(uid, VALUE).and_then(|b| described::value(kind, b));
                there.push((uid, order, held));
            }
        }
        // A value that is not in the list here, such as 0, would go without anybody asking for it.
        if !new.list.is_empty() && there.iter().any(|(.., v)| v.as_ref().is_none_or(CustomValue::is_blank)) {
            return not_yet(format!("a change in the list of '{}', which has a value that this program does not show", new.name));
        }
        let rows = &self.values.rows;
        let highest = |at: usize| rows.iter().filter(|r| super::live(r)).filter_map(|r| u32_at(&r.data, at)).max().unwrap_or(0);
        let (mut last, mut free) = (highest(NUMBER_AT), highest(0));
        let mut orders: Vec<u32> = there.iter().map(|(_, order, _)| *order).collect();
        let mut stay = HashSet::new();
        let mut order_of = HashMap::new();
        for (n, item) in new.list.iter().enumerate() {
            let same = |(uid, _, v): &&(u32, u32, Option<CustomValue>)| {
                !stay.contains(uid) && v.as_ref().is_some_and(|v| custom::same(v, &item.value))
            };
            let uid = match there.iter().find(same) {
                Some((uid, ..)) => *uid,
                None => {
                    (last, free) = (last + 1, free + 1);
                    orders.push(free);
                    let sort: u16 = match kind {
                        FieldKind::Text | FieldKind::Flag => 0x15,
                        FieldKind::Number => 0x0f,
                        FieldKind::Cost => 0x09,
                        FieldKind::Duration => 0x06,
                        FieldKind::Date | FieldKind::Start => 0x04,
                        FieldKind::Finish => 0x1b,
                    };
                    self.values.rows.push(Row {
                        entry: vec![0, 0, 0, 0, 0, 0, 0, 0, 0xd3, 1],
                        data: [0, last, 1].into_iter().flat_map(u32::to_le_bytes).chain([0; 2]).collect(),
                        entry2: vec![0, 0, 0, 0, 0, 0, 0, 0, 0x1f, 0],
                        data2: [&new_id()[..], &sort.to_le_bytes(), &id].concat(),
                    });
                    last
                }
            };
            stay.insert(uid);
            order_of.insert(uid, n);
            self.values.set(uid, VALUE, bytes(kind, &item.value)?);
            self.values.set(uid, PLACE, (n as f64 + 1.0).to_le_bytes().into());
            match item.description.trim() {
                "" => self.values.unset(uid, DESCRIPTION),
                words => self.values.set(uid, DESCRIPTION, text(words)),
            }
        }
        self.values.rows.retain(|r| !(in_list(r) && u32_at(&r.data, NUMBER_AT).is_some_and(|u| !stay.contains(&u))));
        let gone: HashSet<u32> = there.iter().map(|(uid, ..)| *uid).filter(|u| !stay.contains(u)).collect();
        self.values.take_out(|v| gone.contains(&v.uid));
        // All values of all lists are counted through, those of one list in their order.
        orders.sort_unstable();
        for r in self.values.rows.iter_mut().filter(|r| in_list(r)) {
            let Some((uid, n)) = u32_at(&r.data, NUMBER_AT).and_then(|u| Some((u, *order_of.get(&u)?))) else { continue };
            r.data[..4].copy_from_slice(&orders[n].to_le_bytes());
            // Whether it has a description.
            r.entry[9] = r.entry[9] & !2 | if self.values.values.iter().any(|v| v.uid == uid && v.field == DESCRIPTION) { 2 } else { 0 };
        }
        Ok(())
    }

    /// Writes the formula of a field, its way to roll up and its pictures.
    fn work_out(&mut self, old: &CustomField, new: &CustomField, plan: &Project) -> Result<(), WriteError> {
        let field = fields::id(new.owner, new.key);
        let name = plan.field_name(new.owner, new.key);
        let mut rule = self.rule(field).cloned().unwrap_or_else(Rule::new);
        if old.formula != new.formula {
            rule.parts[FORMULA] = match &new.formula {
                None => vec![],
                Some(t) => {
                    let words = exchange::custom::formula_for_file(plan, new.owner, t);
                    let Some(words) = words else { return not_yet(format!("the formula of '{name}'")) };
                    let mut b = text(&words);
                    b.resize(b.len().next_multiple_of(8), 0);
                    b
                }
            };
        }
        let in_use = new.formula.is_some() || !new.list.is_empty();
        let summary = match new.rollup {
            Some(_) => 2,
            None if new.summary_formula => 5,
            None => u32::from(in_use),
        };
        let how = new.rollup.map_or(0, |r| r.code());
        rule.marks = rule.marks & !0xffff_f0e0 | summary << 5 | how << 12 | u32::from(in_use) << 16;
        if old.indicators != new.indicators {
            let shown = &rule.parts[PICTURES[0]];
            let read = described::rules(shown, new.key.kind);
            if rule.marks & SHOWS_PICTURES != 0 {
                if read.is_none() {
                    return not_yet(format!("other pictures for '{name}', which has some by rules that this program does not have"));
                }
                if PICTURES[1..].iter().any(|n| rule.parts[*n] != *shown) {
                    return not_yet(format!("other pictures for '{name}', whose summary tasks have rules of their own"));
                }
            }
            // A picture that this program does not have stays, as long as its rule does.
            let read = read.filter(|_| rule.marks & SHOWS_PICTURES != 0).unwrap_or_default();
            let mut b = vec![];
            for i in &new.indicators {
                match read.iter().find(|r| r.indicator == *i) {
                    Some(r) => b.extend_from_slice(&shown[r.at.clone()]),
                    None => b.extend(picture(new.key.kind, i)?),
                }
            }
            rule.marks &= !SHOWS_PICTURES;
            if !b.is_empty() {
                // Summary tasks and the plan itself have those of the tasks.
                rule.marks |= SHOWS_PICTURES | 0x0c;
            }
            PICTURES.iter().for_each(|n| rule.parts[*n] = b.clone());
        }
        self.rules.retain(|(f, _)| *f != field);
        if !rule.is_plain() {
            self.rules.push((field, rule));
            self.rules.sort_by_key(|(f, _)| *f);
        }
        // Every field with a rule has an entry.
        self.of(new.owner).entry(new.owner, new.key);
        Ok(())
    }
}

/// What a file says about its custom fields, read when it is needed for the first time.
fn opened<'a>(fields: &'a mut Option<Fields>, file: &Package) -> Result<&'a mut Fields, WriteError> {
    match fields {
        Some(f) => Ok(f),
        None => Ok(fields.insert(Fields::read(file)?)),
    }
}

impl Tables {
    /// Gives tasks and resources what is in their custom fields, and the plan what it says about the fields.
    pub fn fill_in(&mut self, before: &Project, after: &Project, file: &mut Package) -> Result<Vec<String>, WriteError> {
        let (mut before, mut after) = (before.clone(), after.clone());
        with_all_used(&mut before);
        let grown = with_all_used(&mut after);
        let (before, after) = (&before, &after);
        let mut notes = vec![];
        for (owner, key, more) in grown {
            let known = before.custom_field(owner, key).map_or(0, |f| f.list.len());
            if after.custom_field(owner, key).is_some_and(|f| f.list.len() > known) {
                notes.push(format!(
                    "{more} {} typed in '{}' {} in its list of values too, as Microsoft Project does it.",
                    if more == 1 { "value" } else { "values" },
                    after.field_name(owner, key),
                    if more == 1 { "is" } else { "are" },
                ));
            }
        }
        // What was said about the fields first, since a value that is chosen from a list points to it there.
        let (old, new) = (&before.properties.custom_fields, &after.properties.custom_fields);
        let mut fields = None;
        if old != new {
            opened(&mut fields, file)?.describe(before, after)?;
        }
        let choices = match new.iter().any(|f| !f.list.is_empty()) {
            true => opened(&mut fields, file)?.choices(after),
            false => Choices::default(),
        };
        let list = |p: &Project, f: &CustomField| p.custom_field(f.owner, f.key).map(|f| f.list.clone()).unwrap_or_default();
        let anew = old.iter().chain(new).filter(|f| list(before, f) != list(after, f)).map(|f| (f.owner, f.key)).collect();

        let (were, are) = (worked_out(before), worked_out(after));
        let rolled: Vec<&CustomField> = new.iter().filter(|f| f.rollup.is_some()).collect();
        let was: HashMap<_, _> = before.tasks.iter().map(|t| (t.uid, Held(&t.custom, &were))).collect();
        for t in &after.tasks {
            let (puts, given) = Held(&t.custom, &are).changes(was.get(&t.uid), FieldOwner::Task, &choices, &anew)?;
            let row = self.row(t.uid)?;
            put::apply(None, &puts, &mut self.tasks, &self.task, row, t.uid)?;
            for key in given {
                let fields = opened(&mut fields, file)?;
                fields.free(before, FieldOwner::Task, key)?;
                if !(t.calc.summary && rolled.iter().any(|f| f.key == key)) {
                    fields.used(key);
                }
            }
        }
        // What a field is rolled up to for the plan as a whole.
        for f in rolled {
            let whole = |p: &Project| p.custom_field(f.owner, f.key).and_then(|f| scheduler::formula::whole(p, f));
            let now = whole(after);
            if whole(before) != now {
                let row = self.row(0)?;
                put::apply(None, &value(f.owner, f.key, now.as_ref())?, &mut self.tasks, &self.task, row, 0)?;
            }
        }

        let was: HashMap<_, _> = before.resources.iter().map(|r| (r.uid, Held(&r.custom, &were))).collect();
        for r in &after.resources {
            let (puts, given) = Held(&r.custom, &are).changes(was.get(&r.uid), FieldOwner::Resource, &choices, &anew)?;
            let row = self.person[&r.uid];
            put::apply(None, &puts, &mut self.resources, &self.resource, row, r.uid)?;
            for key in given {
                opened(&mut fields, file)?.free(before, FieldOwner::Resource, key)?;
            }
        }
        fields.map_or(Ok(()), |f| f.write(file))?;
        Ok(notes)
    }
}

/// A rule for a picture.
fn picture(kind: FieldKind, i: &core_model::Indicator) -> Result<Vec<u8>, WriteError> {
    let Some((image, test)) = described::numbers(i) else { return not_yet("a picture that this program does not have") };
    let mut b = [image, test].map(u32::to_le_bytes).concat();
    let sort: u16 = match kind {
        FieldKind::Text => 0x08,
        FieldKind::Number | FieldKind::Cost => 0x05,
        FieldKind::Duration => 0x03,
        FieldKind::Date | FieldKind::Start | FieldKind::Finish => 0x13,
        FieldKind::Flag => 0x0b,
    };
    for v in &i.values {
        b.extend(1u32.to_le_bytes());
        b.extend(sort.to_le_bytes());
        b.extend(bytes(kind, v)?);
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No test plan has such pictures, so they are put there: what Microsoft Project shows and this program does not have
    /// is not written over.
    #[test]
    fn pictures_that_are_not_known_here_are_not_written_over() {
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/mpp/opx-indicators.mpp")).unwrap();
        let (file, plan) = (Package::open(&bytes).unwrap(), crate::from_mpp(&bytes).unwrap().project);
        let old = plan.properties.custom_fields.iter().find(|f| f.key.to_string() == "number1").unwrap();
        let field = fields::id(old.owner, old.key);
        let new = CustomField { indicators: old.indicators[1..].to_vec(), ..old.clone() };
        let change = |spoil: &dyn Fn(&mut Rule)| {
            let mut all = Fields::read(&file).unwrap();
            spoil(&mut all.rules.iter_mut().find(|(f, _)| *f == field).unwrap().1);
            all.work_out(old, &new, &plan).map_err(|e| e.to_string())
        };
        assert_eq!(change(&|_| {}), Ok(()));
        let summaries = change(&|r| r.parts[PICTURES[1]].clear()).unwrap_err();
        assert!(summaries.contains("rules of their own"), "{summaries}");
        // The first eight bytes of a rule are its picture and its test.
        let unknown = change(&|r| PICTURES.iter().for_each(|n| r.parts[*n][4..8].fill(0x77))).unwrap_err();
        assert!(unknown.contains("does not have"), "{unknown}");
    }
}
