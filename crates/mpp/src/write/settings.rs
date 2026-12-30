//! The settings of the plan: its dates, its days, its currency, the mask of its WBS codes, and what it is about.

use super::put::{date, fits, text};
use super::{not_yet, summary, WriteError};
use crate::package::Package;
use chrono::NaiveDateTime;
use core_model::project::Properties;
use core_model::{wbs, Project};

/// The title, as Microsoft Project knows it. It stands also in the property set of the document, which it writes and does not read.
pub const TITLE: u32 = 0x0240_0008;
const START: u32 = 0x0240_0002;
const FINISH: u32 = 0x0240_0003;
/// 1 when the plan is scheduled from its start.
const FROM_START: u32 = 0x0240_0004;
/// The name of its calendar.
const CALENDAR: u32 = 0x0240_000e;
const CURRENCY: u32 = 0x0240_0010;
/// In days, however long those are.
const CRITICAL_SLACK: u32 = 0x0240_0014;
const DAY: u32 = 0x0240_001d;
const WEEK: u32 = 0x0240_001e;
const MONTH: u32 = 0x0240_138f;
const STATUS_DATE: u32 = 0x0240_0045;
const NEW_TASKS_MANUAL: u32 = 0x0240_13c8;
const WBS_MASK: u32 = 0x0240_138b;
const WBS_PREFIX: u32 = 0x0240_13be;
/// Whether Microsoft Project leaves out who made the plan when it saves it.
pub const NAMELESS: u32 = 0x0240_13b6;

/// The most that Microsoft Project takes: letters in a title and in the sign of the currency, days of slack.
const MOST: (usize, usize, i64) = (255, 7, 9999);

/// How many days of slack make a task critical.
fn slack(p: &Properties) -> i64 {
    let day = p.time.minutes_per_day.max(1);
    (p.critical_slack_limit + day / 2).div_euclid(day)
}

/// The settings as far as an `.mpp` can hold them.
pub fn plain(p: &mut Properties) {
    p.title = p.title.trim().to_owned();
    if p.title.is_empty() {
        p.title = "Project".into();
    }
    for t in [&mut p.author, &mut p.manager, &mut p.company] {
        *t = t.trim_end_matches('\0').to_owned();
    }
    p.critical_slack_limit = slack(p) * p.time.minutes_per_day;
    if p.schedule_from_finish {
        // Worked out from the finish.
        p.start = NaiveDateTime::default();
    } else {
        p.finish = None;
    }
    // Levels that the mask does not name count like this.
    if let Some(mask) = p.wbs_code.as_mut().filter(|m| m.levels.is_empty()) {
        mask.levels.push(wbs::WbsLevel { sequence: wbs::SEQUENCES[0].into(), length: 0, separator: ".".into() });
    }
    (p.pool, p.sharers) = (None, vec![]);
    p.styles = Default::default();
    (p.reports, p.drawings, p.macros) = (vec![], vec![], vec![]);
}

/// What about the settings cannot be written.
pub fn unwritable(p: &Project) -> Option<String> {
    let s = &p.properties;
    let t = s.time;
    let far = |d: Option<NaiveDateTime>| d.is_some_and(|d| !fits(d));
    let broken = |t: &str| t.trim().contains(char::is_control);
    let odd = [
        (s.title.trim().encode_utf16().count() > MOST.0, "a title of more than 255 letters"),
        ([&s.title, &s.author, &s.manager, &s.company].iter().any(|t| broken(t)), "a title or name with a line break in it"),
        (s.currency_symbol.encode_utf16().count() > MOST.1, "a currency symbol of more than 7 letters"),
        (far((!s.schedule_from_finish).then_some(s.start)), "a start of the plan before 1984 or after 2149"),
        (far(s.finish.filter(|_| s.schedule_from_finish)), "a finish of the plan before 1984 or after 2149"),
        (far(s.status_date), "a status date before 1984 or after 2149"),
        (!(1..=1440).contains(&t.minutes_per_day), "a day of more than 24 hours"),
        (!(1..=10_080).contains(&t.minutes_per_week), "a week of more than 168 hours"),
        (!(1..=99).contains(&t.days_per_month), "a month of more than 99 days"),
        (!(0..=MOST.2).contains(&slack(s)), "a slack of more than 9999 days for critical tasks"),
    ];
    odd.iter().find(|(odd, _)| *odd).map(|(_, what)| (*what).into())
}

/// What of the settings has no place in a file, in words for the user.
pub fn notes(p: &Project) -> Vec<String> {
    let s = &p.properties;
    let own = [
        (!s.styles.is_empty(), "text and bar styles"),
        (!s.reports.is_empty(), "reports"),
        (!s.drawings.is_empty(), "drawings on the chart"),
        (!s.macros.is_empty(), "macros"),
        (s.pool.is_some() || !s.sharers.is_empty(), "the link to other plans that share these resources"),
    ];
    let own: Vec<&str> = own.iter().filter(|(there, _)| *there).map(|(_, what)| *what).collect();
    let mut out = vec![];
    if !own.is_empty() {
        out.push(format!("Not kept in an .mpp file, only in a Regatta file: {}.", own.join(", ")));
    }
    let exact = s.critical_slack_limit;
    if exact != slack(s) * s.time.minutes_per_day {
        out.push(format!("The slack at which tasks are critical is rounded to whole days: {}.", slack(s)));
    }
    out
}

/// What the plan's list of properties says, but for the mask of the codes. `span` is when its tasks begin and end.
pub fn values(p: &Project) -> Vec<(u32, Vec<u8>)> {
    let s = &p.properties;
    let (first, last) = (p.tasks.iter().map(|t| t.calc.start).min(), p.tasks.iter().map(|t| t.calc.finish).max());
    let finish = s.finish.filter(|_| s.schedule_from_finish);
    let (start, finish) = match finish {
        Some(finish) => (first.unwrap_or(finish), finish),
        None => (s.start, last.unwrap_or(s.start)),
    };
    let short = |v: i64| (v as u16).to_le_bytes().to_vec();
    let long = |v: i64| (v as u32).to_le_bytes().to_vec();
    // These two end with a zero more than other texts.
    let more = |t: &str| [text(t), vec![0; 2]].concat();
    let calendar = p.calendar(s.calendar_uid).map(|c| c.name.as_str()).unwrap_or_default();
    let prefix = s.wbs_code.as_ref().map_or("", |m| m.prefix.as_str());
    let mut named = s.clone();
    plain(&mut named);
    vec![
        (TITLE, more(&named.title)),
        (START, date(Some(start))),
        (FINISH, date(Some(finish))),
        (FROM_START, short((!s.schedule_from_finish).into())),
        (CALENDAR, more(calendar)),
        (CURRENCY, more(&s.currency_symbol)),
        (CRITICAL_SLACK, long(slack(s))),
        (DAY, long(s.time.minutes_per_day)),
        (WEEK, long(s.time.minutes_per_week)),
        (MONTH, short(s.time.days_per_month)),
        (STATUS_DATE, date(s.status_date)),
        (NEW_TASKS_MANUAL, vec![if s.new_tasks_manual { 0xff } else { 0 }, 0]),
        (WBS_PREFIX, if prefix.is_empty() { vec![0; 2] } else { more(prefix) }),
    ]
}

/// The mask of the codes. After its levels stand its two options, that new tasks get a code and that no two are the same,
/// which stay as they are in the file; and the prefix once more.
pub fn mask(p: &Project, file: &Package) -> (u32, Vec<u8>) {
    let there = file.property(WBS_MASK);
    let mut p = p.properties.clone();
    plain(&mut p);
    let Some(mask) = &p.wbs_code else { return (WBS_MASK, vec![0; 4]) };
    let mut out = (mask.levels.len() as u32).to_le_bytes().to_vec();
    for l in &mask.levels {
        let sequence = wbs::SEQUENCES.iter().position(|s| *s == l.sequence).unwrap_or(0) as u16;
        out.extend([sequence, l.length.into()].into_iter().flat_map(u16::to_le_bytes));
        out.extend(text(&l.separator));
        out.resize(out.len().next_multiple_of(4), 0);
        out.extend([0; 4]);
    }
    let count = crate::container::u32_at(&there, 0).unwrap_or(0) as usize;
    let options = Some(count).filter(|c| *c > 0).and_then(|c| crate::container::u32_at(&there, c.checked_mul(12)?.checked_add(4)?));
    let options = options.unwrap_or(5) & !2 | if mask.prefix.is_empty() { 0 } else { 2 };
    out.extend(options.to_le_bytes());
    out.extend(text(&mask.prefix));
    (WBS_MASK, out)
}

/// Puts what is different in the settings in the file.
pub fn write(file: &mut Package, before: &Project, after: &Project, notes: &mut Vec<String>) -> Result<(), WriteError> {
    for ((key, was), (_, is)) in values(before).into_iter().zip(values(after)) {
        if was != is {
            file.replace_property(key, &is)?;
        }
    }
    let (mut was, mut is) = (before.properties.clone(), after.properties.clone());
    plain(&mut was);
    plain(&mut is);
    if was.wbs_code != is.wbs_code {
        let (key, mask) = mask(after, file);
        file.replace_property(key, &mask)?;
    }
    let mut set = |stream: &str, all: &[(u32, &String, &String)]| {
        let changed: Vec<(u32, &str)> = all.iter().filter(|(_, was, is)| was != is).map(|(id, _, is)| (*id, is.as_str())).collect();
        if changed.is_empty() {
            return Ok(());
        }
        match summary::with(file.document(stream), &changed, &[]) {
            Some(new) => Ok(file.put_document(stream, new)?),
            None => not_yet("a change in the title, author, manager or company, for which this file has no place"),
        }
    };
    set("SummaryInformation", &[(summary::TITLE, &was.title, &is.title), (summary::AUTHOR, &was.author, &is.author)])?;
    set(
        "DocumentSummaryInformation",
        &[(summary::MANAGER, &was.manager, &is.manager), (summary::COMPANY, &was.company, &is.company)],
    )?;
    let names = |p: &Properties| [p.author.clone(), p.manager.clone(), p.company.clone()];
    if names(&was) != names(&is) && names(&is).iter().any(|n| !n.is_empty()) && file.property(NAMELESS).iter().any(|b| *b != 0) {
        file.replace_property(NAMELESS, &[0; 2])?;
        notes.push(
            "This file was set to leave out who made it whenever Microsoft Project saves it. That is off now, \
             because the plan has an author, a manager or a company."
                .into(),
        );
    }
    Ok(())
}
