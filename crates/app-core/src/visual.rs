//! Visual Reports: the plan's figures as a table for a spreadsheet's pivot table, one row per
//! task, resource or assignment, or per one of those in each day, week, month, quarter or year.

use crate::Result;
use chrono::{Datelike, Duration as Span, NaiveDate};
use core_model::{Project, Uid};
use std::collections::BTreeMap;

/// The tables that can be written, and the stretches of time usage can be summed over.
pub(crate) const KINDS: [&str; 6] =
    ["taskUsage", "resourceUsage", "assignmentUsage", "taskSummary", "resourceSummary", "assignmentSummary"];
pub(crate) const LEVELS: [&str; 5] = ["days", "weeks", "months", "quarters", "years"];

/// One field of a line. A leading = + - or @ would run as a formula in a spreadsheet.
fn field(s: &str) -> String {
    let risky = s.starts_with(['=', '+', '-', '@']) && s.parse::<f64>().is_err();
    let s = if risky { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

fn line(out: &mut String, fields: &[String]) {
    out.push_str(&fields.iter().map(|f| field(f)).collect::<Vec<_>>().join(","));
    out.push_str("\r\n");
}

/// Minutes as hours, and money, with no more digits than they need.
fn hours(minutes: f64) -> String {
    number(minutes / 60.0)
}
fn number(n: f64) -> String {
    let text = format!("{n:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// The stretch of time a day belongs to, written so that it sorts by time.
fn period(day: NaiveDate, level: &str) -> String {
    match level {
        "weeks" => (day - Span::days(i64::from(day.weekday().num_days_from_monday()))).to_string(),
        "months" => format!("{}-{:02}", day.year(), day.month()),
        "quarters" => format!("{} Q{}", day.year(), (day.month() - 1) / 3 + 1),
        "years" => day.year().to_string(),
        _ => day.to_string(),
    }
}

/// Work, actual work and cost, summed.
#[derive(Default, Clone, Copy)]
struct Sum {
    work: f64,
    actual: f64,
    cost: f64,
}
impl Sum {
    fn fields(self) -> [String; 3] {
        [hours(self.work), hours(self.actual), number(self.cost)]
    }
}

/// The table of one kind as CSV text.
pub(crate) fn table(p: &Project, kind: &str, level: &str) -> Result<String> {
    if !KINDS.contains(&kind) {
        return Err(format!("no report data called '{kind}'").into());
    }
    if !LEVELS.contains(&level) {
        return Err(format!("usage cannot be summed by '{level}'").into());
    }
    let task = |uid: Uid| p.task(uid).map(|t| t.name.clone()).unwrap_or_default();
    let resource = |uid: Uid| p.resource(uid).map(|r| r.name.clone()).unwrap_or_default();
    let head = |names: &[&str]| names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>();
    let figures = ["Work (hours)", "Actual Work (hours)", "Cost"];
    let mut out = String::new();
    if kind == "taskSummary" {
        line(&mut out, &head(&[
            "ID", "Task", "Outline Level", "Summary", "Start", "Finish", "% Complete", "Work (hours)", "Actual Work (hours)", "Cost",
        ]));
        for t in &p.tasks {
            let c = &t.calc;
            line(&mut out, &[
                c.id.to_string(), t.name.clone(), t.outline_level.to_string(),
                if c.summary { "Yes" } else { "No" }.to_string(), c.start.date().to_string(), c.finish.date().to_string(),
                number(c.percent_complete), hours(c.work as f64), hours(c.actual_work as f64), number(c.cost),
            ]);
        }
        return Ok(out);
    }
    let days = scheduler::daily_work(p)?;
    // The rows in the order of the plan: by time first where there is time, then by task or resource as listed.
    let order = |uid: Uid, tasks: bool| -> usize {
        if tasks { p.tasks.iter().position(|t| t.uid == uid) } else { p.resources.iter().position(|r| r.uid == uid) }
            .unwrap_or(usize::MAX)
    };
    let timed = kind.ends_with("Usage");
    let mut sums: BTreeMap<(String, usize, usize), (Uid, Uid, Sum)> = BTreeMap::new();
    for d in &days {
        let when = if timed { period(d.date, level) } else { String::new() };
        let key = match kind {
            "taskUsage" => (when, order(d.task, true), 0),
            "resourceUsage" | "resourceSummary" => (when, order(d.resource, false), 0),
            _ => (when, order(d.task, true), order(d.resource, false)),
        };
        let s = &mut sums.entry(key).or_insert((d.task, d.resource, Sum::default())).2;
        s.work += d.minutes;
        s.actual += d.actual_minutes;
        s.cost += d.cost;
    }
    let who: &[&str] = match kind {
        "taskUsage" => &["Task"],
        "resourceUsage" => &["Resource", "Type"],
        "resourceSummary" => &["Resource", "Type"],
        _ => &["Task", "Resource"],
    };
    let title = match level {
        "weeks" => "Week",
        "months" => "Month",
        "quarters" => "Quarter",
        "years" => "Year",
        _ => "Day",
    };
    let mut names = if timed { vec![title] } else { vec![] };
    names.extend_from_slice(who);
    names.extend_from_slice(&figures);
    line(&mut out, &head(&names));
    let kind_of = |uid: Uid| p.resource(uid).map(|r| format!("{:?}", r.kind)).unwrap_or_default();
    // A resource with no work is still a line of the summary.
    if kind == "resourceSummary" {
        for (i, r) in p.resources.iter().enumerate() {
            sums.entry((String::new(), i, 0)).or_insert((0, r.uid, Sum::default()));
        }
    }
    for ((when, ..), (t, r, sum)) in sums {
        let mut fields = if timed { vec![when] } else { vec![] };
        match kind {
            "taskUsage" => fields.push(task(t)),
            "resourceUsage" | "resourceSummary" => fields.extend([resource(r), kind_of(r)]),
            _ => fields.extend([task(t), resource(r)]),
        }
        fields.extend(sum.fields());
        line(&mut out, &fields);
    }
    Ok(out)
}
