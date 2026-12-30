//! What an `.mpp` says about its custom fields: names, lists of values, formulas, how summary tasks are
//! worked out, and pictures shown in place of a value.
//!
//! It stands in four places. `TBkndTask/Props` and `TBkndRsc/Props` hold the names, and which field has which
//! list. `TBkndOutlCode` holds the values of the lists. The plan's own properties hold how strict each list
//! is, and a block with the formulas and the pictures.

use crate::container::{f64_at, properties, records, text, u16_at, u32_at, Container};
use crate::tables::{beside, date};
use core_model::{CustomValue, FieldKey, FieldKind, FieldOwner, Indicator, IndicatorTest, ListItem};
use exchange::custom::Described;
use exchange::{count, fields, listing, units};
use std::collections::HashMap;

/// In the properties of a table: its custom fields.
pub const FIELDS: u32 = 0x0440_0001;
/// In the properties of the plan: its lists of values, and its formulas and pictures.
pub const LISTS: u32 = 0x0240_138c;
pub const RULES: u32 = 0x0240_1390;
/// A value of a list: what it stands for, the value itself, and its place in the list.
pub const DESCRIPTION: u16 = 0x08;
pub const VALUE: u16 = 0x16;
pub const PLACE: u16 = 0x17;

/// More values than this in all lists together is no plan of anybody's: only a damaged file, where many fields
/// share one long list.
const MOST_VALUES: usize = 1_000_000;

pub type Guid = [u8; 16];

pub fn guid(b: &[u8], at: usize) -> Option<Guid> {
    b.get(at..at.checked_add(16)?)?.try_into().ok()
}

/// The names given to fields, and the list each field takes its values from. First come three parts, each
/// with its length, of which the first holds the names; then the fields themselves. With each list, whether it is in use:
/// Microsoft Project takes one that is not from its field as soon as it opens the file.
fn fields_of(b: &[u8]) -> (HashMap<u32, String>, HashMap<u32, (Guid, bool)>) {
    let (mut names, mut lists) = (HashMap::new(), HashMap::new());
    let entries = u32_at(b, 8).unwrap_or(0) as usize;
    for e in b.get(12..).unwrap_or_default().as_chunks::<8>().0.iter().take(entries) {
        let (Some(field), Some(at)) = (u32_at(e, 0), u32_at(e, 4)) else { continue };
        let from = (at as usize).saturating_add(4);
        // A name has at most 50 letters.
        let name = b.get(from..).map(|b| text(&b[..b.len().min(104)])).unwrap_or_default();
        names.entry(field).or_insert(name);
    }
    let mut at = 0usize;
    for _ in 0..3 {
        let Some(next) = u32_at(b, at).and_then(|n| at.checked_add(4 + n as usize)) else { return (names, lists) };
        at = next;
    }
    let count = u32_at(b, at).unwrap_or(0) as usize;
    for e in at.checked_add(8).and_then(|at| b.get(at..)).unwrap_or_default().as_chunks::<88>().0.iter().take(count) {
        if let (Some(field), Some(list)) = (u32_at(e, 0), guid(e, 36).filter(|g| *g != [0; 16])) {
            lists.entry(field).or_insert((list, u32_at(e, 16) == Some(1)));
        }
    }
    (names, lists)
}

/// Which lists take values that are not in them.
fn open_lists(b: &[u8]) -> HashMap<Guid, bool> {
    let mut out = HashMap::new();
    let mut at = 4usize;
    for _ in 0..u32_at(b, 0).unwrap_or(0) {
        let (Some(list), Some(levels)) = (guid(b, at), u32_at(b, at + 16)) else { break };
        at += 20;
        if levels > 0 {
            let Some(after) = (levels as usize).checked_mul(12).and_then(|n| n.checked_add(at)) else { break };
            let Some(marks) = u16_at(b, after) else { break };
            out.insert(list, marks & 1 == 0);
            at = after + 6;
        }
    }
    out
}

/// A value as a list or a rule holds it.
pub fn value(kind: FieldKind, b: &[u8]) -> Option<CustomValue> {
    Some(match kind {
        FieldKind::Text => CustomValue::Text(text(b)),
        FieldKind::Number => CustomValue::Number(f64_at(b, 0)?),
        FieldKind::Cost => CustomValue::Number(f64_at(b, 0)? / 100.0),
        // Tenths of a minute, and the unit it was typed in.
        FieldKind::Duration => {
            let minutes = i64::from(u32_at(b, 0)? as i32) / 10;
            CustomValue::Duration(units::duration(minutes, u16_at(b, 4).map(u32::from), false))
        }
        FieldKind::Date | FieldKind::Start | FieldKind::Finish => CustomValue::Date(date(b, 0)?),
        FieldKind::Flag => CustomValue::Flag(u16_at(b, 0)? != 0),
    })
}

/// A value of a list before it is known what kind of field the list is for: its place, itself, what it stands for, and
/// its number.
type Raw = (f64, Vec<u8>, String, u32);

/// What a task or a resource has in a field whose list is in use, instead of the value: two marks, the number of the
/// value in the lists, its id, and four bytes of nothing.
const PICK: [u8; 2] = [1, 7];
const PICK_SIZE: usize = 26;

pub fn pick(number: u32, id: Guid) -> Vec<u8> {
    [&PICK[..], &number.to_le_bytes(), &id, &[0; 4]].concat()
}

/// What was chosen from the lists: for each task and resource, by its number, the values of the fields whose lists are in
/// use. Nothing where a field has a value that was not chosen, from before it had its list: Microsoft Project does not
/// show those either.
pub type Picked = HashMap<(FieldOwner, i64), Vec<(FieldKey, Option<CustomValue>)>>;

fn values(c: &mut Container) -> HashMap<Guid, Vec<Raw>> {
    let (meta, data) = (c.stream("TBkndOutlCode/FixedMeta"), c.stream("TBkndOutlCode/FixedData"));
    let belongs = c.stream("TBkndOutlCode/Fixed2Data");
    let mut said = beside(c, "TBkndOutlCode", &[DESCRIPTION, VALUE, PLACE]);
    let mut out: HashMap<Guid, Vec<Raw>> = HashMap::new();
    for r in records("TBkndOutlCode/FixedMeta", &meta, &data).filter(|r| r.flags & 6 == 0) {
        // First comes an order that is not the one of the list, then the value's number. The second list has the
        // same values in the same places: the value's name, its kind, its list's name.
        let list = r.number.checked_mul(34).and_then(|at| guid(&belongs, at + 18));
        let (Some(id), Some(list)) = (u32_at(&data[r.at], 4).map(i64::from), list) else { continue };
        let Some(value) = said.remove(&(id, VALUE)) else { continue };
        let place = said.get(&(id, PLACE)).and_then(|b| f64_at(b, 0)).unwrap_or(f64::MAX);
        let description = said.get(&(id, DESCRIPTION)).map(|b| text(b)).unwrap_or_default();
        let Ok(number) = u32::try_from(id) else { continue };
        out.entry(list).or_default().push((place, value, description, number));
    }
    out.values_mut().for_each(|l| l.sort_by(|a, b| a.0.total_cmp(&b.0)));
    out
}

/// The picture for a number of Microsoft Project's list (`PjIndicator`), and whether it is that picture and
/// not one that comes near: of the same colour, and where there is none of that shape, of another.
fn picture(number: u32) -> Option<(&'static str, bool)> {
    Some(match number {
        1 | 7 => ("circle-green", true),
        2 => ("circle-yellow", true),
        3 => ("circle-red", true),
        6 | 8 => ("circle-blue", true),
        12 | 13 => ("circle-grey", true),
        14 => ("flag-green", true),
        15 => ("flag-yellow", true),
        16 => ("flag-red", true),
        18 | 19 => ("flag-blue", true),
        21 => ("flag-grey", true),
        22 => ("square-green", true),
        23 => ("square-yellow", true),
        24 => ("square-red", true),
        54 => ("check-green", true),
        55 => ("cross-red", true),
        9 | 11 | 64 => ("circle-red", false),
        10 | 62 => ("circle-blue", false),
        4 | 5 | 45..=51 | 65 => ("circle-grey", false),
        17 => ("flag-grey", false),
        20 => ("flag-red", false),
        27 | 32 | 37 => ("square-green", false),
        28 | 33 | 38 => ("square-yellow", false),
        29 | 34 | 39 => ("square-red", false),
        25 | 26 | 30 | 31 | 35 | 36 | 52 => ("square-grey", false),
        40..=44 | 57 | 58 => ("square-blue", false),
        53 | 56 => ("warn-yellow", false),
        59 | 61 | 63 => ("circle-yellow", false),
        60 => ("circle-green", false),
        _ => return None,
    })
}

/// A rule's test by its number, `PjComparison`, to which the file adds a thousand; without that it is any value.
fn test(number: u32) -> Option<IndicatorTest> {
    use IndicatorTest::*;
    const ALL: [IndicatorTest; 11] = [
        Within, Greater, Less, GreaterOrEqual, LessOrEqual, Equals, NotEquals, Contains, NotWithin, NotContains, ContainsExactly,
    ];
    match number {
        0 | 1011 => Some(Any),
        _ => ALL.get(number.checked_sub(1000)? as usize).copied(),
    }
}

/// The numbers of a rule's picture and of its test: the other way round.
pub fn numbers(i: &Indicator) -> Option<(u32, u32)> {
    let like = |very: bool| (1..=65).find(|n| picture(*n) == Some((i.image.as_str(), very)));
    let test = std::iter::once(0).chain(1000..=1010).find(|n| test(*n) == Some(i.test));
    like(true).or_else(|| like(false)).zip(test)
}

/// A rule for a picture, and where it stands.
#[derive(Debug, PartialEq)]
pub struct Rule {
    pub indicator: Indicator,
    /// Whether the picture is the very one of the file.
    very: bool,
    pub at: std::ops::Range<usize>,
}

/// The rules for the pictures of a field. Nothing when one of them is not a rule here: the first that holds decides, so
/// the others would come out wrong without it.
pub fn rules(b: &[u8], kind: FieldKind) -> Option<Vec<Rule>> {
    let (mut out, mut at) = (vec![], 0usize);
    while at < b.len() {
        let (number, test) = (u32_at(b, at)?, test(u32_at(b, at + 4)?)?);
        let (image, very) = picture(number)?;
        let from = at;
        at += 8;
        let mut values = vec![];
        for _ in 0..test.takes() {
            // 1 is a value; anything else is another field to compare with.
            if u32_at(b, at)? != 1 {
                return None;
            }
            let data = b.get(at + 6..)?;
            let length = match u16_at(b, at + 4)? {
                8 => 2 * (data.as_chunks::<2>().0.iter().position(|c| *c == [0, 0])? + 1),
                5 => 8,
                3 => 6,
                0x13 => 4,
                0x0b => 2,
                _ => return None,
            };
            values.push(value(kind, data.get(..length)?)?);
            at += 6 + length;
        }
        out.push(Rule { indicator: Indicator { test, values, image: image.into() }, very, at: from..at });
    }
    Some(out)
}

/// What cannot be kept of the rules, by the names of the fields.
#[derive(Default)]
struct Lost {
    /// Formulas with a date that can be read two ways.
    dates: Vec<String>,
    unread: Vec<String>,
    near: Vec<String>,
    summaries: Vec<String>,
}

/// The formula, the way to roll up and the pictures of each field.
fn rules_of(b: &[u8], described: &mut HashMap<u32, Described>, lost: &mut Lost) {
    let entries = u32_at(b, 4).unwrap_or(0) as usize;
    let mut seen = vec![];
    for e in b.get(8..).unwrap_or_default().as_chunks::<8>().0.iter().take(entries) {
        let (Some(number), Some(at)) = (u32_at(e, 0), u32_at(e, 4)) else { continue };
        let Some(d) = field(described, number).filter(|_| !seen.contains(&number)) else { continue };
        seen.push(number);
        let Some(b) = b.get(at as usize..) else { continue };
        let Some(marks) = u32_at(b, 0) else { continue };
        // The formula runs from here to the first of seven ends; the last three are those of the rules for
        // pictures: of tasks, of summary tasks, and of the plan itself.
        let end = |n: usize| u32_at(b, 8 + 4 * n).map(|v| v as usize);
        let part = |from: Option<usize>, to: Option<usize>| b.get(from?..to?);
        if marks >> 16 == 1 {
            let formula = part(Some(36), end(0)).map(text).filter(|f| !f.is_empty());
            d.formula = formula.as_deref().and_then(month_first);
            if formula.is_some() && d.formula.is_none() {
                lost.dates.push(d.label());
            }
        }
        match marks >> 5 & 7 {
            2 => d.rollup = Some(marks >> 12 & 0xf),
            m if m & 4 != 0 => d.summary_formula = true,
            _ => {}
        }
        if marks & 2 != 0 {
            let of_tasks = part(end(3), end(4)).unwrap_or_default();
            match rules(of_tasks, d.key.kind) {
                Some(list) => {
                    if list.iter().any(|r| !r.very) {
                        lost.near.push(d.label());
                    }
                    d.indicators = list.into_iter().map(|r| r.indicator).collect();
                }
                None => lost.unread.push(d.label()),
            }
            if part(end(4), end(5)).is_some_and(|b| b != of_tasks) {
                lost.summaries.push(d.label());
            }
        }
    }
}

/// A formula with its dates month first. The file has them in the order in which Windows wrote dates where the
/// plan was saved, and does not say which that is. Nothing when a date could be one or the other.
fn month_first(formula: &str) -> Option<String> {
    let mut out = String::new();
    // What stands between quotation marks is text; dates stand between two #.
    for (i, words) in formula.split('"').enumerate() {
        if i > 0 {
            out.push('"');
        }
        for (n, piece) in words.split('#').enumerate() {
            if n > 0 {
                out.push('#');
            }
            let date = || {
                let (a, rest) = piece.split_once('/')?;
                let (b, rest) = rest.split_once('/')?;
                Some((a.trim().parse::<u8>().ok()?, b.trim().parse::<u8>().ok()?, rest))
            };
            match date().filter(|_| i % 2 == 0 && n % 2 == 1) {
                Some((a, b, _)) if a <= 12 && b <= 12 && a != b => return None,
                Some((a, b, rest)) if a > 12 => out.push_str(&format!("{b}/{a}/{rest}")),
                _ => out.push_str(piece),
            }
        }
    }
    Some(out)
}

/// The description of a field by its number, made if there is none yet.
fn field(described: &mut HashMap<u32, Described>, number: u32) -> Option<&mut Described> {
    let (owner, key): (FieldOwner, FieldKey) = fields::of(number)?;
    Some(described.entry(number).or_insert_with(|| Described::new(owner, key)))
}

/// All custom fields the file describes, and notes on what is left out.
pub fn read(c: &mut Container, plan: &HashMap<u32, &[u8]>, notes: &mut Vec<String>) -> (Vec<Described>, Picked) {
    let of_plan = |key: u32| plan.get(&key).copied().unwrap_or_default();
    let mut described = HashMap::new();
    let (lists, open) = (values(c), open_lists(of_plan(LISTS)));
    let mut room = MOST_VALUES;
    let mut idle = vec![];
    let mut picked = Picked::new();
    for (table, owner) in [("TBkndTask", FieldOwner::Task), ("TBkndRsc", FieldOwner::Resource)] {
        let stream = c.stream(&format!("{table}/Props"));
        let mut chosen: HashMap<u16, (FieldKey, HashMap<u32, CustomValue>)> = HashMap::new();
        let (names, of) = fields_of(properties(&stream).get(&FIELDS).copied().unwrap_or_default());
        for (number, name) in names {
            if let Some(d) = field(&mut described, number) {
                d.alias = Some(name.trim().to_string()).filter(|n| !n.is_empty());
            }
        }
        for (number, (list, in_use)) in of {
            let (Some(d), Some(raw)) = (field(&mut described, number), lists.get(&list)) else { continue };
            if !in_use {
                idle.push((d.owner, d.key, d.label()));
                continue;
            }
            let Some(left) = room.checked_sub(raw.len()) else { continue };
            room = left;
            let choices = raw.iter().filter_map(|(_, b, _, number)| Some((*number, value(d.key.kind, b)?))).collect();
            chosen.insert(number as u16, (d.key, choices));
            let item = |(_, b, description, _): &Raw| {
                Some(ListItem { value: value(d.key.kind, b)?, description: description.trim().to_string() })
            };
            d.list = raw.iter().filter_map(item).collect();
            d.allow_other = open.get(&list).copied().unwrap_or(false);
        }
        let numbers: Vec<u16> = chosen.keys().copied().collect();
        for ((uid, field), b) in if numbers.is_empty() { HashMap::new() } else { beside(c, table, &numbers) } {
            let Some((key, choices)) = chosen.get(&field) else { continue };
            let number = u32_at(&b, 2).filter(|_| b.len() == PICK_SIZE && b.starts_with(&PICK));
            picked.entry((owner, uid)).or_default().push((*key, number.and_then(|n| choices.get(&n).cloned())));
        }
    }
    if !idle.is_empty() {
        idle.sort();
        let names: Vec<String> = idle.into_iter().map(|(_, _, label)| label).collect();
        notes.push(format!(
            "The list of values of {} is not in use: Microsoft Project saved it without its mark, and leaves it out itself when it opens the file: {}.",
            count(names.len(), "custom field", "custom fields"),
            listing(&names)
        ));
    }
    let mut lost = Lost::default();
    rules_of(of_plan(RULES), &mut described, &mut lost);
    if !lost.dates.is_empty() {
        notes.push(format!(
            "The formula of {} is not kept: it has a date of which the file does not tell whether the day or the month comes first. The file has no values for it either, so the field is empty here until the formula is typed again: {}.",
            count(lost.dates.len(), "custom field", "custom fields"),
            listing(&lost.dates)
        ));
    }
    let said = [
        (lost.unread, "has pictures", "have pictures", "by a rule there is none of here, such as one that compares with another field. The value itself is shown"),
        (lost.near, "has pictures", "have pictures", "that are not all among the ones here. The nearest one is shown"),
        (lost.summaries, "has pictures", "have pictures", "by other rules for summary tasks. Here the rules are the same for every task"),
    ];
    for (names, one, many, what) in said.into_iter().filter(|s| !s.0.is_empty()) {
        notes.push(format!("{} {what}: {}.", count(names.len(), &format!("custom field {one}"), &format!("custom fields {many}")), listing(&names)));
    }
    let mut out: Vec<Described> = described.into_values().collect();
    out.sort_by_key(|d| (d.owner, d.key));
    (out, picked)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(picture: u32, test: u32, values: &[(u16, &[u8])]) -> Vec<u8> {
        let mut b = [picture.to_le_bytes(), test.to_le_bytes()].concat();
        for (kind, data) in values {
            b.extend(1u32.to_le_bytes());
            b.extend(kind.to_le_bytes());
            b.extend(*data);
        }
        b
    }

    #[test]
    fn a_rule_that_is_none_here_takes_the_others_with_it() {
        let five = 5.0f64.to_le_bytes();
        let greater = rule(1, 1001, &[(5, &five)]);
        let list = rules(&greater, FieldKind::Number).unwrap();
        let first = &list[0].indicator;
        assert!(list[0].very && first.test == IndicatorTest::Greater && first.values == [CustomValue::Number(5.0)]);
        assert_eq!(list[0].at, 0..greater.len());
        // A picture that has no like here comes near, and is said to.
        assert!(!rules(&rule(57, 0, &[]), FieldKind::Number).unwrap()[0].very);
        // Compared with another field; a picture and a test nobody knows; cut short.
        let mut with_field = greater.clone();
        with_field.extend(rule(1, 1001, &[]));
        with_field.extend(7u32.to_le_bytes());
        with_field.extend(0x0b40_0057u32.to_le_bytes());
        assert_eq!(rules(&with_field, FieldKind::Number), None);
        assert_eq!(rules(&rule(66, 0, &[]), FieldKind::Number), None);
        assert_eq!(rules(&rule(1, 1012, &[]), FieldKind::Number), None);
        assert_eq!(rules(&greater[..greater.len() - 1], FieldKind::Number), None);
    }

    #[test]
    fn a_date_that_can_be_read_two_ways_is_not_guessed_at() {
        let same = |f: &str| month_first(f).as_deref() == Some(f);
        assert!(same("[Start]>#1/13/2026#") && same("[Start]>#3/3/2026 8:00#") && same("[Duration]/480"));
        assert_eq!(month_first("[Start]>#13/1/2026 8:00#").unwrap(), "[Start]>#1/13/2026 8:00#");
        assert_eq!(month_first("IIf([Start]>#6/1/2026#,1,2)"), None);
        // In a text it is no date.
        assert!(same("\"#6/1/2026#\" & [Name]"));
    }

    #[test]
    fn every_picture_named_is_one_of_ours() {
        assert_eq!((picture(0), picture(66)), (None, None));
        for n in 1..=65 {
            assert!(core_model::INDICATOR_IMAGES.contains(&picture(n).unwrap().0), "{n}");
        }
        // And every one of ours has a number, which is read as the same picture again; so has every test.
        for image in core_model::INDICATOR_IMAGES {
            let of = |test| numbers(&Indicator { test, values: vec![], image: image.into() });
            assert_eq!(of(IndicatorTest::Any).and_then(|(n, _)| picture(n)).map(|(i, _)| i), Some(image));
            assert_eq!(of(IndicatorTest::ContainsExactly), of(IndicatorTest::Any).map(|(n, _)| (n, 1010)));
        }
    }

    #[test]
    fn descriptions_that_lie_about_their_length_end_early() {
        for b in [&[0xffu8; 200][..], &[0; 200], &[1; 200], &[]] {
            let (names, lists) = fields_of(b);
            assert!(names.len() <= 25 && lists.len() <= 2);
            assert!(open_lists(b).len() <= 10);
            let mut described = HashMap::new();
            rules_of(b, &mut described, &mut Lost::default());
            assert!(described.is_empty());
        }
    }
}
