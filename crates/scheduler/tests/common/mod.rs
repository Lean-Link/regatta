#![allow(dead_code)]
use core_model::*;
use scheduler::schedule;

/// 2026-01-05 is a Monday. `at("01-05 08:00")` is that morning.
pub fn at(text: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(&format!("2026-{text}"), "%Y-%m-%d %H:%M").unwrap()
}

pub fn date(text: &str) -> NaiveDate {
    at(&format!("{text} 00:00")).date()
}

pub const DAY: i64 = 480;

/// A project of level-1 tasks named A, B, C... with the given lengths in days, from Mon 5 Jan.
pub fn tasks(days: &[f64]) -> Project {
    let mut p = Project::new("T", date("01-05"));
    for (i, d) in days.iter().enumerate() {
        let uid = p.alloc_uid();
        let name = char::from(b'A' + (i % 26) as u8).to_string();
        p.tasks.push(Task::new(uid, &name, Duration::working((d * DAY as f64) as i64)));
    }
    p
}

/// Links row `a` to row `b` (1-based).
pub fn link(p: &mut Project, a: usize, b: usize, kind: LinkType, lag: Lag) {
    let from = p.tasks[a - 1].uid;
    p.tasks[b - 1].predecessors.push(Dependency::new(from, kind, lag));
}

pub fn fs(p: &mut Project, a: usize, b: usize) {
    link(p, a, b, LinkType::Fs, Lag::NONE);
}

pub fn constrain(p: &mut Project, row: usize, kind: ConstraintType, when: &str) {
    p.tasks[row - 1].constraint = kind;
    p.tasks[row - 1].constraint_date = Some(at(when));
}

pub fn levels(p: &mut Project, levels: &[u32]) {
    for (t, l) in p.tasks.iter_mut().zip(levels) {
        t.outline_level = *l;
    }
}

pub fn person(p: &mut Project, name: &str, rate: f64) -> Uid {
    let uid = p.alloc_uid();
    p.resources.push(Resource::work(uid, name, rate));
    uid
}

/// Puts a resource on a row at `units`, with work = duration x units.
pub fn assign(p: &mut Project, row: usize, resource: Uid, units: f64) {
    let uid = p.alloc_uid();
    let t = &p.tasks[row - 1];
    let mut a = Assignment::new(uid, t.uid, resource, units);
    a.work = (t.duration.minutes as f64 * units) as i64;
    p.assignments.push(a);
}

pub fn run(p: &mut Project) {
    schedule(p).unwrap();
}

/// `"01-05 08:00 > 01-06 17:00"`.
pub fn span(p: &Project, row: usize) -> String {
    let c = &p.tasks[row - 1].calc;
    format!("{} > {}", c.start.format("%m-%d %H:%M"), c.finish.format("%m-%d %H:%M"))
}

pub fn slack(p: &Project, row: usize) -> (i64, i64) {
    let c = &p.tasks[row - 1].calc;
    (c.total_slack, c.free_slack)
}
