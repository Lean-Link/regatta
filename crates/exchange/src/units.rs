//! The numbers Microsoft Project's files use for the unit of a duration.

use core_model::{Duration, TimeUnit};

const UNITS: [TimeUnit; 5] =
    [TimeUnit::Minute, TimeUnit::Hour, TimeUnit::Day, TimeUnit::Week, TimeUnit::Month];

/// 3 = m, 4 = em, 5 = h ... 12 = emo; the same plus 32 when estimated.
pub fn duration_format(unit: TimeUnit, elapsed: bool, estimated: bool) -> u32 {
    let i = UNITS.iter().position(|u| *u == unit).unwrap_or(2) as u32;
    3 + 2 * i + u32::from(elapsed) + if estimated { 32 } else { 0 }
}

pub fn parse_duration_format(code: u32) -> (TimeUnit, bool, bool) {
    let estimated = (35..=44).contains(&code);
    let base = if estimated { code - 32 } else { code };
    if (3..=12).contains(&base) {
        (UNITS[((base - 3) / 2) as usize], base % 2 == 0, estimated)
    } else {
        (TimeUnit::Day, false, estimated)
    }
}

pub fn duration(minutes: i64, format: Option<u32>, estimated: bool) -> Duration {
    let (unit, elapsed, flag) = parse_duration_format(format.unwrap_or(7));
    Duration { minutes, elapsed, unit, estimated: flag || estimated }
}
