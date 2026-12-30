//! Durations as people type them: `5d`, `2 ewks`, `4h?`.

use crate::project::ModelError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TimeUnit {
    Minute,
    Hour,
    #[default]
    Day,
    Week,
    Month,
}

/// How many working minutes a "day", "week" and "month" stand for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeSettings {
    pub minutes_per_day: i64,
    pub minutes_per_week: i64,
    pub days_per_month: i64,
}

impl Default for TimeSettings {
    fn default() -> Self {
        Self { minutes_per_day: 480, minutes_per_week: 2400, days_per_month: 20 }
    }
}

impl TimeSettings {
    /// Minutes in one `unit`; elapsed units are calendar time (24h days, 7-day weeks, 30-day months).
    pub fn unit_minutes(&self, unit: TimeUnit, elapsed: bool) -> i64 {
        match (unit, elapsed) {
            (TimeUnit::Minute, _) => 1,
            (TimeUnit::Hour, _) => 60,
            (TimeUnit::Day, false) => self.minutes_per_day.max(1),
            (TimeUnit::Week, false) => self.minutes_per_week.max(1),
            (TimeUnit::Month, false) => (self.days_per_month * self.minutes_per_day).max(1),
            (TimeUnit::Day, true) => 1440,
            (TimeUnit::Week, true) => 10_080,
            (TimeUnit::Month, true) => 43_200,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Duration {
    /// Working minutes, or calendar minutes when `elapsed`.
    pub minutes: i64,
    #[serde(default)]
    pub elapsed: bool,
    #[serde(default)]
    pub unit: TimeUnit,
    #[serde(default)]
    pub estimated: bool,
}

impl Default for Duration {
    fn default() -> Self {
        Self { minutes: 480, elapsed: false, unit: TimeUnit::Day, estimated: true }
    }
}

/// Splits `text` into (number, unit, elapsed, estimated). The unit defaults to `default_unit`.
pub(crate) fn parse_amount(
    text: &str,
    default_unit: TimeUnit,
) -> Result<(f64, TimeUnit, bool, bool), ModelError> {
    let bad = || ModelError::Invalid(format!("'{}' is not a valid duration", text.trim()));
    let mut s = text.trim().to_ascii_lowercase();
    let estimated = s.ends_with('?');
    if estimated {
        s.pop();
    }
    let s = s.trim();
    let split = s
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+')))
        .unwrap_or(s.len());
    let (number, unit) = s.split_at(split);
    let value: f64 = number.replace(',', ".").parse().map_err(|_| bad())?;
    if !value.is_finite() || value.abs() > 1.0e7 {
        return Err(bad());
    }
    let unit = unit.trim();
    let known = |u: &str| {
        Some(match u {
            "m" | "min" | "mins" | "minute" | "minutes" => TimeUnit::Minute,
            "h" | "hr" | "hrs" | "hour" | "hours" => TimeUnit::Hour,
            "d" | "dy" | "day" | "days" => TimeUnit::Day,
            "w" | "wk" | "wks" | "week" | "weeks" => TimeUnit::Week,
            "mo" | "mon" | "mons" | "month" | "months" => TimeUnit::Month,
            _ => return None,
        })
    };
    if unit.is_empty() {
        return Ok((value, default_unit, false, estimated));
    }
    if let Some(u) = known(unit) {
        return Ok((value, u, false, estimated));
    }
    match unit.strip_prefix('e').and_then(|u| known(u.trim())) {
        Some(u) => Ok((value, u, true, estimated)),
        None => Err(bad()),
    }
}

impl Duration {
    pub fn working(minutes: i64) -> Self {
        Self { minutes, elapsed: false, unit: TimeUnit::Day, estimated: false }
    }

    pub fn days(days: i64) -> Self {
        Self::working(days * 480)
    }

    pub fn elapsed(minutes: i64) -> Self {
        Self { minutes, elapsed: true, unit: TimeUnit::Day, estimated: false }
    }

    pub fn parse(text: &str, settings: &TimeSettings) -> Result<Self, ModelError> {
        let (value, unit, elapsed, estimated) = parse_amount(text, TimeUnit::Day)?;
        if value < 0.0 {
            return Err(ModelError::Invalid("a duration cannot be negative".into()));
        }
        let minutes = (value * settings.unit_minutes(unit, elapsed) as f64).round() as i64;
        Ok(Self { minutes, elapsed, unit, estimated })
    }

    pub fn format(&self, settings: &TimeSettings) -> String {
        let text = format_amount(self.minutes, self.unit, self.elapsed, settings);
        if self.estimated {
            format!("{text}?")
        } else {
            text
        }
    }
}

/// `2.5 days`, `1 wk`, `3 edays`.
pub fn format_amount(minutes: i64, unit: TimeUnit, elapsed: bool, s: &TimeSettings) -> String {
    let value = minutes as f64 / s.unit_minutes(unit, elapsed) as f64;
    let rounded = (value * 100.0).round() / 100.0;
    let single = (rounded.abs() - 1.0).abs() < 1e-9;
    let name = match (unit, single) {
        (TimeUnit::Minute, true) => "min",
        (TimeUnit::Minute, false) => "mins",
        (TimeUnit::Hour, true) => "hr",
        (TimeUnit::Hour, false) => "hrs",
        (TimeUnit::Day, true) => "day",
        (TimeUnit::Day, false) => "days",
        (TimeUnit::Week, true) => "wk",
        (TimeUnit::Week, false) => "wks",
        (TimeUnit::Month, true) => "mon",
        (TimeUnit::Month, false) => "mons",
    };
    format!("{rounded} {}{name}", if elapsed { "e" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_units_and_flags() {
        let s = TimeSettings::default();
        assert_eq!(Duration::parse("5d", &s).unwrap().minutes, 2400);
        assert_eq!(Duration::parse("5", &s).unwrap().minutes, 2400);
        assert_eq!(Duration::parse("1.5 wks", &s).unwrap().minutes, 3600);
        assert_eq!(Duration::parse("1mo", &s).unwrap().minutes, 9600);
        assert_eq!(Duration::parse("30 mins", &s).unwrap().minutes, 30);
        let e = Duration::parse("2 edays?", &s).unwrap();
        assert!(e.elapsed && e.estimated);
        assert_eq!(e.minutes, 2880);
    }

    #[test]
    fn rejects_nonsense() {
        let s = TimeSettings::default();
        for bad in ["", "abc", "-3d", "4 parsecs", "1e400", "5dd"] {
            assert!(Duration::parse(bad, &s).is_err(), "{bad}");
        }
    }

    #[test]
    fn format_round_trips() {
        let s = TimeSettings::default();
        for text in ["1 day", "2.5 days", "3 wks", "1 emon", "4 hrs?", "0 days"] {
            assert_eq!(Duration::parse(text, &s).unwrap().format(&s), text);
        }
    }
}
