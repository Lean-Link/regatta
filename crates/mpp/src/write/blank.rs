//! What a new `.mpp` begins as: an empty plan that Microsoft Project saved, which is part of the program.
//!
//! The views, tables, filters and groups that Microsoft Project puts in every file are taken out: whoever opens a new
//! file there sees it in their own. It holds nobody's name, company or folder. The ids that Microsoft Project gave it,
//! all of which end alike, end in [`MARK`] there, and every new file gets an ending of its own.

use super::put::{date, new_id};
use super::task::field;
use super::{summary, Tables, WriteError};
use crate::package::Package;
use crate::MppError;
use chrono::{Datelike, Days, Local, NaiveDateTime, TimeZone, Timelike};

const BLANK: &[u8] = include_bytes!("../blank.mpp");
/// The end of every id in the blank file.
const MARK: [u8; 10] = *b"\xf2\x11Regatta0";

const CREATED: u32 = 0x0240_0006;
/// When it was saved last: twice as a date, and once with a number for each part of it.
const SAVED: [u32; 2] = [0x0240_0007, 0x0240_13b1];
const SAVED_PARTS: u32 = 0x0240_1394;
/// The first sprint of a new plan, which nothing here shows: where its start and its finish stand.
const SPRINTS: (&str, usize) = ("TBkndSprint/FixedData", 62);

/// The end of an id in the way that people read it.
fn spelled(end: &[u8; 10]) -> Vec<u8> {
    let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02X}")).collect::<String>();
    let all = format!("{}{}-{}-{}", hex(&end[1..2]), hex(&end[..1]), hex(&end[2..4]), hex(&end[4..]));
    all.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn end_ids(file: &mut Package, from: &[u8; 10], to: &[u8; 10]) {
    file.replace_everywhere(from, to);
    file.replace_everywhere(&spelled(from), &spelled(to));
}

/// An empty plan of its own, made at `now`.
pub fn fresh(now: NaiveDateTime) -> Result<Vec<u8>, WriteError> {
    let mut file = Package::open(BLANK)?;
    let mut end = *new_id().first_chunk::<10>().unwrap_or(&MARK);
    // The kind of an id that is made by chance, and the bits that say so.
    (end[1], end[2]) = (end[1] & 0x0f | 0x40, end[2] & 0x3f | 0x80);
    end_ids(&mut file, &MARK, &end);

    let when = date(Some(now));
    file.replace_property(CREATED, &when)?;
    for key in SAVED {
        file.replace_property(key, &when)?;
    }
    let parts = [now.year() as u32, now.month(), now.weekday().num_days_from_sunday(), now.day(), now.hour(), now.minute(), now.second(), 0];
    file.replace_property(SAVED_PARTS, &parts.iter().flat_map(|n| (*n as u16).to_le_bytes()).collect::<Vec<_>>())?;

    let (stream, at) = SPRINTS;
    let mut sprints = file.plan(stream).to_vec();
    let end_of = now.date().checked_add_days(Days::new(13)).and_then(|d| d.and_hms_opt(17, 0, 0));
    if let Some(place) = sprints.get_mut(at..at + 8) {
        place[..4].copy_from_slice(&date(now.date().and_hms_opt(8, 0, 0)));
        place[4..].copy_from_slice(&date(end_of));
        file.put(stream, sprints)?;
    }

    let mut tables = Tables::read(&file)?;
    let row = tables.row(0)?;
    tables.task.put(&mut tables.tasks.rows[row], field::CREATED, &when)?;
    tables.write(&mut file)?;

    // Counted in tenths of a millionth of a second since 1601, in the time of Greenwich.
    let since = Local.from_local_datetime(&now).earliest().map_or(now.and_utc().timestamp(), |t| t.timestamp());
    let stamp = (since + 11_644_473_600).max(0) as u64 * 10_000_000;
    let document = summary::with(
        file.document("SummaryInformation"),
        &[],
        &[(summary::CREATED, stamp), (summary::SAVED, stamp)],
    );
    file.put_document("SummaryInformation", document.ok_or_else(|| MppError::Damaged("it is not whole".into()))?)?;
    Ok(file.bytes()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::put::text;
    use crate::container::u32_at;

    /// Where a file keeps what a plan looks like in Microsoft Project, and the lists there that the test plan has something in.
    const LOOKS: &str = "/   214";
    const LISTS: [&str; 5] = ["CV_iew", "CTable", "CFilter", "CGrouping", "CEdl"];
    /// Among the properties there: the fonts, the two views that are shown, and a page to begin with.
    const SHOWN: [u32; 4] = [0x0340_0000, 0x0340_0007, 0x0340_0008, 0x0340_0022];

    /// Takes out all that Microsoft Project's own design is in. The lists stay, with nothing in them: without them it
    /// does not open the file.
    fn without_looks(file: &mut Package) {
        for list in LISTS {
            for part in ["FixedData", "Var2Data"] {
                file.stream_mut(&format!("{LOOKS}/{list}/{part}")).clear();
            }
            for (part, head) in [("FixedMeta", 16), ("VarMeta", 24)] {
                let meta = file.stream_mut(&format!("{LOOKS}/{list}/{part}"));
                meta.truncate(head);
                meta[8..].fill(0);
            }
        }
        let props = file.stream_mut(&format!("{LOOKS}/Props"));
        let (mut at, mut left, mut count) = (16, props[..16].to_vec(), 0u32);
        while let (Some(length), Some(key)) = (u32_at(props, at), u32_at(props, at + 4)) {
            let end = at + 12 + (length as usize).next_multiple_of(2);
            if !SHOWN.contains(&key) {
                let from = left.len() + 12;
                left.extend_from_slice(&props[at..end]);
                count += 1;
                // How many records a list has, and how many bytes of values.
                if matches!(key >> 16, 0x0100 | 0x0001) {
                    left[from..].fill(0);
                }
            }
            at = end;
        }
        let all = (left.len() as u32 - 4).to_le_bytes();
        left[..4].copy_from_slice(&all);
        left[4..8].copy_from_slice(&all);
        left[12..16].copy_from_slice(&count.to_le_bytes());
        *props = left;
    }

    fn is_without_looks(file: &mut Package) -> bool {
        let lists = LISTS.iter().all(|list| {
            ["FixedData", "Var2Data"].iter().all(|part| file.stream_mut(&format!("{LOOKS}/{list}/{part}")).is_empty())
        });
        let props = file.stream_mut(&format!("{LOOKS}/Props")).clone();
        without_looks(file);
        lists && *file.stream_mut(&format!("{LOOKS}/Props")) == props
    }

    /// The XML of a plan without the names of the views, filters, groups and tables.
    fn xml_without_looks(xml: &str) -> String {
        let mut left = xml.to_owned();
        for list in ["Views", "Filters", "Groups", "Tables"] {
            let (first, last) = (format!("<{list}>"), format!("</{list}>"));
            if let (Some(from), Some(to)) = (left.find(&first), left.find(&last)) {
                // With the whole of its lines.
                let from = left[..from].trim_end_matches([' ', '\t']).len();
                let to = to + last.len();
                let to = left.len() - left[to..].trim_start_matches(['\r', '\n']).len();
                left.replace_range(from..to, "");
            }
        }
        left
    }

    /// The test plans, which go along with the source of the program, are kept without them as well. With MPP_STRIP=1
    /// they are taken out, as they must be of every plan that Microsoft Project has saved anew.
    #[test]
    fn the_test_plans_have_no_views_of_microsoft_project() {
        let strip = std::env::var("MPP_STRIP").is_ok();
        let mut left = vec![];
        for folder in ["mpp", "mpp-other"] {
            let folder = format!("{}/../../testdata/{folder}", env!("CARGO_MANIFEST_DIR"));
            for path in std::fs::read_dir(&folder).unwrap().map(|f| f.unwrap().path()) {
                let bytes = std::fs::read(&path).unwrap();
                let is = |kind: &str| path.extension().is_some_and(|e| e == kind);
                let clean = if is("xml") {
                    let xml = String::from_utf8(bytes).unwrap();
                    let without = xml_without_looks(&xml);
                    (without != xml).then(|| without.into_bytes())
                } else if folder.ends_with("other") {
                    // Older, or with a password: only there to be refused or read here, so nothing need stay.
                    let mut file = Package::open(&bytes).unwrap();
                    let some = ["/   212", LOOKS].map(|s| file.streams_in(s).filter(|d| !d.is_empty()).map(|d| d.clear()).count());
                    (some != [0, 0]).then(|| file.bytes().unwrap())
                } else if is("mpp") {
                    let mut file = Package::open(&bytes).unwrap();
                    (!is_without_looks(&mut file)).then(|| file.bytes().unwrap())
                } else {
                    None
                };
                match clean {
                    Some(clean) if strip => std::fs::write(&path, clean).unwrap(),
                    Some(_) => left.push(path),
                    None => {}
                }
            }
        }
        assert!(left.is_empty(), "MPP_STRIP=1 takes them out of {left:?}");
    }

    /// The blank file made of a test plan that Microsoft Project saved.
    fn cleaned() -> Vec<u8> {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/mpp/opx-empty.mpp");
        let mut file = Package::open(&std::fs::read(folder).unwrap()).unwrap();
        let id = file.property(0x0240_0029);
        end_ids(&mut file, id[6..].first_chunk().unwrap(), &MARK);
        let wide = |t: &str| t.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        file.replace_everywhere(&wide(r"opx-test-plans\opx-empty"), &wide(r"Documents\RegattaProject"));
        let first = summary::first_only(file.document("DocumentSummaryInformation")).unwrap();
        file.put_document("DocumentSummaryInformation", first).unwrap();
        file.replace_property(super::super::settings::NAMELESS, &[0; 2]).unwrap();
        file.replace_property(super::super::settings::TITLE, &[text("Project"), vec![0; 2]].concat()).unwrap();
        let named = summary::with(file.document("SummaryInformation"), &[(summary::TITLE, "Project")], &[]).unwrap();
        file.put_document("SummaryInformation", named).unwrap();
        let mut tables = Tables::read(&file).unwrap();
        tables.tasks.set(0, super::super::beside::NAME, text("Project"));
        tables.write(&mut file).unwrap();
        without_looks(&mut file);
        file.bytes().unwrap()
    }

    /// The file that is part of the program is this one, and no other. With MPP_BLANK=1 it is made anew.
    #[test]
    fn the_blank_file_is_the_empty_test_plan_without_what_names_it() {
        if std::env::var("MPP_BLANK").is_ok() {
            std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/blank.mpp"), cleaned()).unwrap();
        }
        let (is, should) = (Package::open(BLANK).unwrap(), Package::open(&cleaned()).unwrap());
        assert!(is.same(&should));
        assert!(!is.holds(b"o\0p\0x\0-\0") && !is.holds(b"opx-"));
    }

    /// Neither the blank file nor a new one brings along what Microsoft Project's makers designed.
    #[test]
    fn a_new_file_has_no_views_of_microsoft_project() {
        let now = chrono::NaiveDate::from_ymd_opt(2027, 3, 4).unwrap().and_hms_opt(5, 6, 7).unwrap();
        for file in [BLANK.to_vec(), fresh(now).unwrap()] {
            let mut file = Package::open(&file).unwrap();
            assert!(is_without_looks(&mut file));
            let wide = |t: &str| t.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
            for word in ["Gantt", "Time&line", "Task Name", "Rolled Up", "&All Tasks", "&No Group", "TLViewData", "Segoe UI", "gbui:"] {
                assert!(!file.holds(&wide(word)), "{word}");
            }
            assert!(!file.holds(b"rtf1"));
        }
    }

    #[test]
    fn every_new_file_has_ids_and_times_of_its_own() {
        let now = chrono::NaiveDate::from_ymd_opt(2027, 3, 4).unwrap().and_hms_opt(5, 6, 7).unwrap();
        let [a, b] = [0, 0].map(|_| Package::open(&fresh(now).unwrap()).unwrap());
        for p in [&a, &b] {
            assert!(!p.holds(&MARK) && !p.holds(&spelled(&MARK)));
            let read = crate::from_mpp(&p.bytes().unwrap()).unwrap().project;
            assert_eq!((read.properties.title.as_str(), read.tasks.len()), ("Project", 0));
        }
        assert_ne!(a.property(0x0240_0029), b.property(0x0240_0029));
    }
}
