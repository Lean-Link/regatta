//! The property sets of a document, in which Windows and every Office program look for its title, author, manager and
//! company (MS-OLEPS): a list of sections, each a list of numbered values.

use crate::container::u32_at;

pub const TITLE: u32 = 2;
pub const AUTHOR: u32 = 4;
pub const CREATED: u32 = 12;
pub const SAVED: u32 = 13;
pub const MANAGER: u32 = 14;
pub const COMPANY: u32 = 15;

const CODE_PAGE: u32 = 1;
/// What the parts of the document are called, and how many there are of each kind.
const PARTS: [u32; 2] = [13, 12];
const TEXT: u32 = 30;
const TEXTS: u32 = 0x101e;
const TIME: u32 = 64;
const UTF8: u16 = 65001;
/// Where the list of sections begins: 16 bytes of an id and the place of the section, for each.
const SECTIONS: usize = 28;

fn encoding(page: u16) -> &'static encoding_rs::Encoding {
    let name = match page {
        874 => "windows-874",
        932 => "shift_jis",
        936 => "gbk",
        949 => "euc-kr",
        950 => "big5",
        1250 => "windows-1250",
        1251 => "windows-1251",
        1253 => "windows-1253",
        1254 => "windows-1254",
        1255 => "windows-1255",
        1256 => "windows-1256",
        1257 => "windows-1257",
        1258 => "windows-1258",
        UTF8 => "utf-8",
        _ => "windows-1252",
    };
    encoding_rs::Encoding::for_label(name.as_bytes()).unwrap_or(encoding_rs::WINDOWS_1252)
}

/// A value of the first section: its number and its bytes, which begin with what kind it is.
type Value = (u32, Vec<u8>);

fn first_section(set: &[u8]) -> Option<(usize, usize, Vec<Value>)> {
    let at = u32_at(set, SECTIONS + 16)? as usize;
    let size = u32_at(set, at)? as usize;
    let section = set.get(at..at.checked_add(size)?)?;
    let count = u32_at(section, 4)? as usize;
    let places: Vec<(u32, usize)> =
        (0..count.min(size / 8)).map(|i| Some((u32_at(section, 8 + 8 * i)?, u32_at(section, 12 + 8 * i)? as usize))).collect::<Option<_>>()?;
    let end = |from: usize| places.iter().map(|p| p.1).filter(|p| *p > from).min().unwrap_or(size);
    let values = places.iter().map(|&(id, from)| Some((id, section.get(from..end(from))?.to_vec())));
    Some((at, size, values.collect::<Option<_>>()?))
}

/// A text, ended by a zero and filled up to a multiple of four, which is how long it says it is.
fn text_value(b: &[u8]) -> Vec<u8> {
    let long = (b.len() + 1).next_multiple_of(4);
    let mut out = [TEXT.to_le_bytes(), (long as u32).to_le_bytes()].concat();
    out.extend_from_slice(b);
    out.resize(8 + long, 0);
    out
}

fn section_of(values: &[Value]) -> Option<Vec<u8>> {
    let mut section = vec![0; 8 + 8 * values.len()];
    for (i, (id, value)) in values.iter().enumerate() {
        let here = u32::try_from(section.len()).ok()?;
        section[8 + 8 * i..12 + 8 * i].copy_from_slice(&id.to_le_bytes());
        section[12 + 8 * i..16 + 8 * i].copy_from_slice(&here.to_le_bytes());
        section.extend(value);
        section.resize(section.len().next_multiple_of(4), 0);
    }
    let long = u32::try_from(section.len()).ok()?;
    section[..4].copy_from_slice(&long.to_le_bytes());
    section[4..8].copy_from_slice(&(values.len() as u32).to_le_bytes());
    Some(section)
}

/// The set with other texts and times in its first section; those that it does not have are added.
/// None when it is no such set.
pub fn with(set: &[u8], texts: &[(u32, &str)], times: &[(u32, u64)]) -> Option<Vec<u8>> {
    let (at, size, mut values) = first_section(set)?;
    let page = values.iter().find(|v| v.0 == CODE_PAGE).and_then(|v| Some(u16::from_le_bytes(*v.1.get(4..)?.first_chunk()?)));
    let mut page = page.unwrap_or(1252);
    let fits = |t: &str| t.is_ascii() || !encoding(page).encode(t).2;
    if !texts.iter().all(|(_, t)| fits(t)) {
        // One way to spell them counts for all texts of the section.
        for (_, v) in values.iter_mut().filter(|v| u32_at(&v.1, 0) == Some(TEXT)) {
            let long = u32_at(v, 4)? as usize;
            let there = v.get(8..8usize.checked_add(long)?)?;
            let there = &there[..there.iter().position(|b| *b == 0).unwrap_or(there.len())];
            *v = text_value(encoding(page).decode_without_bom_handling(there).0.as_bytes());
        }
        // These are only shown by Windows, and are made anew when Microsoft Project saves the file.
        let odd = values.iter().any(|(_, v)| u32_at(v, 0) == Some(TEXTS) && !v.is_ascii());
        values.retain(|(id, _)| !odd || !PARTS.contains(id));
        page = UTF8;
        let said = [2u32.to_le_bytes(), u32::from(page).to_le_bytes()].concat();
        match values.iter_mut().find(|v| v.0 == CODE_PAGE) {
            Some(v) => v.1 = said,
            None => values.insert(0, (CODE_PAGE, said)),
        }
    }
    let texts = texts.iter().map(|(id, t)| (*id, text_value(&encoding(page).encode(t).0)));
    let times = times.iter().map(|(id, t)| (*id, [&TIME.to_le_bytes()[..], &t.to_le_bytes()].concat()));
    for (id, value) in texts.chain(times) {
        match values.iter_mut().find(|v| v.0 == id) {
            Some(v) => v.1 = value,
            None => values.push((id, value)),
        }
    }
    let section = section_of(&values)?;
    let long = section.len();
    let mut out = set.to_vec();
    out.splice(at..at + size, section);
    // The sections after it have moved.
    for i in 1..(u32_at(set, SECTIONS - 4)? as usize).min(set.len() / 20) {
        let place = SECTIONS + 20 * i + 16;
        let was = u32_at(set, place)? as usize;
        if was >= at + size {
            out[place..place + 4].copy_from_slice(&u32::try_from(was - size + long).ok()?.to_le_bytes());
        }
    }
    Some(out)
}

/// The set without what Microsoft Project keeps in it for other programs to show: sums of the plan as it was saved.
#[cfg(test)]
pub fn first_only(set: &[u8]) -> Option<Vec<u8>> {
    let mut values = first_section(set)?.2;
    values.retain(|(id, _)| !PARTS.contains(id));
    let mut out = set[..SECTIONS + 20].to_vec();
    let place = out.len() as u32;
    out[SECTIONS - 4..SECTIONS].copy_from_slice(&1u32.to_le_bytes());
    out[SECTIONS + 16..].copy_from_slice(&place.to_le_bytes());
    out.extend(section_of(&values)?);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A set of two sections, as a file has it for the manager and the company.
    fn set(page: u16, values: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut out = vec![0; SECTIONS + 40];
        out[24] = 2;
        out[SECTIONS + 16] = 68;
        out[SECTIONS + 36] = 68 + 8;
        out.extend([8u32, 0].into_iter().flat_map(u32::to_le_bytes));
        out.extend(b"second");
        let mut all = vec![(CODE_PAGE, [2u32.to_le_bytes(), u32::from(page).to_le_bytes()].concat())];
        all.extend(values.to_vec());
        let mut body = vec![];
        let mut head = vec![];
        for (id, v) in &all {
            head.extend([*id, (8 + 8 * all.len() + body.len()) as u32].into_iter().flat_map(u32::to_le_bytes));
            body.extend(v);
        }
        let size = (8 + head.len() + body.len()) as u32;
        out.splice(68..76, [&size.to_le_bytes()[..], &(all.len() as u32).to_le_bytes(), &head, &body].concat());
        out[SECTIONS + 36..SECTIONS + 40].copy_from_slice(&(68 + size).to_le_bytes());
        out
    }

    fn words(set: &[u8]) -> Vec<(u32, String)> {
        let values = first_section(set).unwrap().2;
        let page = u16::from_le_bytes([values[0].1[4], values[0].1[5]]);
        let read = |v: &[u8]| encoding(page).decode_without_bom_handling(&v[8..]).0.trim_end_matches('\0').to_owned();
        values.iter().filter(|(_, v)| v[0] == 30 && v[1] == 0).map(|(id, v)| (*id, read(v))).collect()
    }

    #[test]
    fn texts_are_put_in_and_everything_else_stays() {
        let old = set(1252, &[(MANAGER, text_value(b"Jos\xe9")), (COMPANY, text_value(b""))]);
        let new = with(&old, &[(COMPANY, "Caf\u{e9} \u{20ac}")], &[]).unwrap();
        assert_eq!(words(&new), [(MANAGER, "José".into()), (COMPANY, "Café €".into())]);
        let second = u32_at(&new, SECTIONS + 36).unwrap() as usize;
        assert_eq!(&new[second..], b"second");
        // One that was not there, and signs that the page does not have: every text is spelled anew.
        let new = with(&new, &[(TITLE, "计划")], &[(SAVED, 7)]).unwrap();
        assert_eq!(words(&new), [(MANAGER, "José".into()), (COMPANY, "Café €".into()), (TITLE, "计划".into())]);
        assert_eq!(&new[u32_at(&new, SECTIONS + 36).unwrap() as usize..], b"second");
        // The same once more changes nothing.
        assert_eq!(with(&new, &[(TITLE, "计划")], &[(SAVED, 7)]).unwrap(), new);
    }

    #[test]
    fn a_damaged_set_is_none() {
        let good = set(1252, &[(MANAGER, text_value(b"Jos\xe9")), (COMPANY, text_value(b""))]);
        assert_eq!(with(&[], &[(TITLE, "x")], &[]), None);
        for i in 0..good.len() {
            let _ = with(&good[..i], &[(TITLE, "计划")], &[]);
            for v in [0, 0xff] {
                let mut bad = good.clone();
                bad[i] = v;
                let _ = with(&bad, &[(TITLE, "计划")], &[]);
            }
        }
    }
}
