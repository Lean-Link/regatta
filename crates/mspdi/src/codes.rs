//! The numeric codes and text forms MSPDI uses.

use chrono::NaiveDateTime;
use core_model::{resource::Accrual, ConstraintType, Lag, LagKind, LinkType, TaskType};
pub use exchange::units::{duration, duration_format, parse_duration_format};

/// `PT8H30M0S`
pub fn span(minutes: i64) -> String {
    let sign = if minutes < 0 { "-" } else { "" };
    let m = minutes.abs();
    format!("{sign}PT{}H{}M0S", m / 60, m % 60)
}

/// Reads an ISO 8601 duration, to the nearest minute.
pub fn parse_span(text: &str) -> Option<i64> {
    let text = text.trim();
    let (sign, rest) = text.strip_prefix('-').map_or((1.0, text), |r| (-1.0, r));
    let rest = rest.strip_prefix('P')?;
    // Microsoft Project puts the sign after the letters: PT-40H0M0S.
    let (sign, rest) = match rest.strip_prefix("T-") {
        Some(r) if !r.contains('-') => (-sign, format!("T{r}")),
        _ => (sign, rest.to_string()),
    };
    let (mut minutes, mut number, mut in_time) = (0.0, String::new(), false);
    for c in rest.chars() {
        match c {
            'T' => in_time = true,
            '0'..='9' | '.' => number.push(c),
            _ => {
                let value: f64 = number.parse().ok()?;
                number.clear();
                minutes += value
                    * match (c, in_time) {
                        ('D', false) => 1440.0,
                        ('H', true) => 60.0,
                        ('M', true) => 1.0,
                        ('S', true) => 1.0 / 60.0,
                        _ => return None,
                    };
            }
        }
    }
    let total = sign * minutes;
    (total.abs() < 1.0e12).then_some(total.round() as i64)
}

pub fn date(t: NaiveDateTime) -> String {
    t.format("%Y-%m-%dT%H:%M:%S").to_string()
}

pub fn parse_date(text: &str) -> Option<NaiveDateTime> {
    let text = text.trim();
    // Ignore a trailing zone or fraction: MSPDI times are local.
    let text = text.get(..19).unwrap_or(text);
    NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S").ok()
}

pub fn constraint(c: ConstraintType) -> u32 {
    ConstraintType::ALL.iter().position(|x| *x == c).unwrap_or(0) as u32
}
pub fn parse_constraint(code: u32) -> ConstraintType {
    ConstraintType::ALL.get(code as usize).copied().unwrap_or_default()
}

pub fn link(kind: LinkType) -> u32 {
    match kind {
        LinkType::Ff => 0,
        LinkType::Fs => 1,
        LinkType::Sf => 2,
        LinkType::Ss => 3,
    }
}
pub fn parse_link(code: u32) -> LinkType {
    match code {
        0 => LinkType::Ff,
        2 => LinkType::Sf,
        3 => LinkType::Ss,
        _ => LinkType::Fs,
    }
}

/// (LinkLag, LagFormat): tenths of a minute, or a percentage with format 19.
pub fn lag(l: Lag) -> (i64, u32) {
    match l.kind {
        LagKind::Percent => (l.value, 19),
        LagKind::Working => (l.value * 10, duration_format(l.unit, false, false)),
        LagKind::Elapsed => (l.value * 10, duration_format(l.unit, true, false)),
    }
}
pub fn parse_lag(value: i64, format: u32) -> Lag {
    if matches!(format, 19 | 20 | 51 | 52) {
        return Lag::percent(value);
    }
    let (unit, elapsed, _) = parse_duration_format(format);
    let kind = if elapsed { LagKind::Elapsed } else { LagKind::Working };
    Lag { value: value / 10, kind, unit }
}

pub fn task_type(t: TaskType) -> u32 {
    match t {
        TaskType::FixedUnits => 0,
        TaskType::FixedDuration => 1,
        TaskType::FixedWork => 2,
    }
}
pub fn parse_task_type(code: u32) -> TaskType {
    match code {
        1 => TaskType::FixedDuration,
        2 => TaskType::FixedWork,
        _ => TaskType::FixedUnits,
    }
}

pub fn accrual(a: Accrual) -> u32 {
    match a {
        Accrual::Start => 1,
        Accrual::End => 2,
        Accrual::Prorated => 3,
    }
}
pub fn parse_accrual(code: u32) -> Accrual {
    match code {
        1 => Accrual::Start,
        2 => Accrual::End,
        _ => Accrual::Prorated,
    }
}

/// Shortest text that reads back as the same number (to 1e-9).
pub fn number(v: f64) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let s = format!("{v:.9}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Money is stored as hundredths.
pub fn money(v: f64) -> String {
    number(v * 100.0)
}
