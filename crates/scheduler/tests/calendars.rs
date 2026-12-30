mod common;
use common::*;
use core_model::*;
use scheduler::WorkTime;

fn standard() -> WorkTime {
    WorkTime::new(&[Calendar::standard(1)], 1).unwrap()
}

#[test]
fn a_day_ends_at_five_not_eight() {
    assert_eq!(standard().add_working_duration(at("01-05 08:00"), 480), at("01-05 17:00"));
}

#[test]
fn lunch_is_skipped() {
    let c = standard();
    assert_eq!(c.add_working_duration(at("01-05 11:00"), 120), at("01-05 14:00"));
    assert_eq!(c.subtract_working_duration(at("01-05 14:00"), 120), at("01-05 11:00"));
}

#[test]
fn weekends_are_skipped_both_ways() {
    let c = standard();
    assert_eq!(c.add_working_duration(at("01-09 13:00"), 480), at("01-12 12:00"));
    assert_eq!(c.subtract_working_duration(at("01-12 12:00"), 480), at("01-09 13:00"));
}

#[test]
fn starting_outside_hours_waits_for_work() {
    let c = standard();
    assert_eq!(c.next_work(at("01-10 10:00")), at("01-12 08:00"));
    assert_eq!(c.prev_work(at("01-11 10:00")), at("01-09 17:00"));
    assert_eq!(c.next_work(at("01-05 12:00")), at("01-05 13:00"));
}

#[test]
fn zero_minutes_changes_nothing() {
    assert_eq!(standard().add_working_duration(at("01-10 10:00"), 0), at("01-10 10:00"));
}

#[test]
fn between_counts_only_working_time_and_is_signed() {
    let c = standard();
    assert_eq!(c.working_duration_between(at("01-05 08:00"), at("01-12 08:00")), 2400);
    assert_eq!(c.working_duration_between(at("01-12 08:00"), at("01-05 08:00")), -2400);
    assert_eq!(c.working_duration_between(at("01-10 08:00"), at("01-11 20:00")), 0);
}

#[test]
fn negative_durations_go_the_other_way() {
    let c = standard();
    assert_eq!(c.add_working_duration(at("01-06 17:00"), -480), at("01-06 08:00"));
}

#[test]
fn round_the_clock_calendar_never_stops() {
    let c = WorkTime::new(&[Calendar::twenty_four_hours(1)], 1).unwrap();
    assert_eq!(c.add_working_duration(at("01-10 22:00"), 1440), at("01-11 22:00"));
    assert_eq!(c.working_duration_between(at("01-05 00:00"), at("01-12 00:00")), 7 * 1440);
}

#[test]
fn night_shift_runs_over_midnight() {
    let c = WorkTime::new(&[Calendar::night_shift(1)], 1).unwrap();
    // Monday 23:00 + 8h, with the 03:00-04:00 break, ends Tuesday 08:00.
    assert_eq!(c.add_working_duration(at("01-05 23:00"), 480), at("01-06 08:00"));
    assert_eq!(c.next_work(at("01-05 08:00")), at("01-05 23:00"));
    // The Friday night shift ends on Saturday morning.
    assert_eq!(c.add_working_duration(at("01-09 23:00"), 480), at("01-10 08:00"));
    assert_eq!(c.next_work(at("01-10 08:00")), at("01-12 23:00"));
}

#[test]
fn holidays_are_skipped() {
    let mut cal = Calendar::standard(1);
    cal.exceptions.push(CalendarException::holiday("Off", date("01-06"), date("01-07")));
    let c = WorkTime::new(&[cal], 1).unwrap();
    assert_eq!(c.add_working_duration(at("01-05 08:00"), 960), at("01-08 17:00"));
    assert!(!c.is_workday(date("01-07")) && c.is_workday(date("01-08")));
}

#[test]
fn an_exception_can_open_a_saturday() {
    let mut cal = Calendar::standard(1);
    let mut x = CalendarException::holiday("Extra", date("01-10"), date("01-10"));
    x.shifts = vec![Shift::hours(9, 13)];
    cal.exceptions.push(x);
    let c = WorkTime::new(&[cal], 1).unwrap();
    assert_eq!(c.next_work(at("01-09 17:00")), at("01-10 09:00"));
    assert_eq!(c.add_working_duration(at("01-09 13:00"), 480), at("01-10 13:00"));
}

#[test]
fn derived_calendars_inherit_hours_and_holidays() {
    let mut base = Calendar::standard(1);
    base.exceptions.push(CalendarException::holiday("Off", date("01-06"), date("01-06")));
    let mut own = Calendar::derived(2, "Ana", 1);
    own.week[4] = Some(vec![]);
    let c = WorkTime::new(&[base, own], 2).unwrap();
    assert!(!c.is_workday(date("01-06")) && !c.is_workday(date("01-09")));
    assert!(c.is_workday(date("01-07")));
}

#[test]
fn work_weeks_change_hours_between_dates_and_holidays_still_win() {
    let mut cal = Calendar::standard(1);
    let mut week: [Option<DayHours>; 7] = std::array::from_fn(|_| None);
    week[0] = Some(vec![Shift::hours(8, 12)]);
    week[1] = Some(vec![Shift::hours(8, 12)]);
    let (from, to) = (date("01-05"), date("01-11"));
    cal.work_weeks.push(WorkWeek { name: "Short".into(), from, to, week });
    cal.exceptions.push(CalendarException::holiday("Off", date("01-06"), date("01-06")));
    let c = WorkTime::new(&[cal], 1).unwrap();
    // Monday is half a day, Tuesday is off, Wednesday is normal.
    assert_eq!(c.add_working_duration(at("01-05 08:00"), 480), at("01-07 12:00"));
    assert_eq!(c.add_working_duration(at("01-12 08:00"), 480), at("01-12 17:00"));
}

#[test]
fn a_day_with_hours_of_its_own_does_not_follow_a_work_week_of_the_base() {
    let mut base = Calendar::standard(1);
    let short = std::array::from_fn(|_| Some(vec![Shift::hours(8, 9)]));
    base.work_weeks.push(WorkWeek { name: "Short".into(), from: date("01-05"), to: date("01-11"), week: short });
    let mut own = Calendar::derived(2, "Ana", 1);
    own.week[1] = Some(vec![Shift::hours(8, 12)]);
    let c = WorkTime::new(&[base, own], 2).unwrap();
    let hours = |d: &str| c.working_duration_between(at(&format!("{d} 00:00")), at(&format!("{d} 23:00")));
    assert_eq!([hours("01-05"), hours("01-06"), hours("01-07")], [60, 240, 60]);
}

#[test]
fn of_two_exceptions_on_a_day_the_rarer_one_counts() {
    let weekly = Recurrence::Weekly { days: vec![1] };
    let x = |name: &str, until: u32, recurrence: &Recurrence| CalendarException {
        shifts: vec![Shift::hours(8, until)],
        recurrence: recurrence.clone(),
        ..CalendarException::holiday(name, date("01-06"), date("01-06"))
    };
    let all = [x("Weekly", 9, &weekly), x("Yearly", 10, &Recurrence::Yearly), x("Once", 11, &Recurrence::Daily)];
    let tuesday = |own: &[&CalendarException], base: &[&CalendarException]| {
        let mut under = Calendar::standard(1);
        under.exceptions = base.iter().map(|&x| x.clone()).collect();
        let mut over = Calendar::derived(2, "Ana", 1);
        over.exceptions = own.iter().map(|&x| x.clone()).collect();
        let c = WorkTime::new(&[under, over], 2).unwrap();
        c.working_duration_between(at("01-06 00:00"), at("01-06 23:00")) / 60
    };
    let [weekly, yearly, once] = &all;
    // Whatever the order they stand in.
    assert_eq!([tuesday(&[weekly, yearly, once], &[]), tuesday(&[once, yearly, weekly], &[])], [3, 3]);
    assert_eq!([tuesday(&[weekly, yearly], &[]), tuesday(&[yearly, weekly], &[])], [2, 2]);
    // One of the calendar itself counts before any of the one below.
    assert_eq!(tuesday(&[weekly], &[once]), 1);
}

#[test]
fn calendars_without_working_time_are_refused() {
    let mut cal = Calendar::standard(1);
    cal.week = std::array::from_fn(|_| Some(vec![]));
    assert!(WorkTime::new(&[cal], 1).is_none());
    assert!(WorkTime::new(&[], 1).is_none());
}

#[test]
fn intersection_is_time_working_in_both() {
    let all = [Calendar::standard(1), Calendar::night_shift(2), Calendar::twenty_four_hours(3)];
    let c = |uid| WorkTime::new(&all, uid).unwrap();
    assert_eq!(c(3).intersect(&c(1)).unwrap().add_working_duration(at("01-05 08:00"), 480), at("01-05 17:00"));
    assert!(c(1).intersect(&c(2)).is_none());
}

proptest::proptest! {
    /// Counting jumps over ordinary weeks; adding up every single day has to give the same.
    #[test]
    fn long_spans_count_the_same_as_day_by_day(
        from in 0i64..600_000,
        length in 0i64..900_000,
        holidays in proptest::collection::vec((0i64..1000, 0i64..12), 0..5),
        short in (0i64..1000, 0i64..60),
        both in proptest::bool::ANY,
    ) {
        let day = |n: i64| date("01-05") + chrono::Duration::days(n);
        let mut cal = Calendar::standard(1);
        for (d, n) in holidays {
            cal.exceptions.push(CalendarException::holiday("Off", day(d), day(d + n)));
        }
        let mut week: [Option<DayHours>; 7] = std::array::from_fn(|_| None);
        week[2] = Some(vec![Shift::hours(6, 11)]);
        let (from_day, to) = (day(short.0), day(short.0 + short.1));
        let special = WorkWeek { name: "Short".into(), from: from_day, to, week };
        let mut night = Calendar::twenty_four_hours(2);
        if both { night.work_weeks.push(special) } else { cal.work_weeks.push(special) }
        let all = [cal, night];
        let time = |uid| WorkTime::new(&all, uid).unwrap();
        let c = if both { time(1).intersect(&time(2)).unwrap() } else { time(1) };
        let a = at("01-05 00:00") + chrono::Duration::minutes(from);
        let b = a + chrono::Duration::minutes(length);
        let slow: i64 = c.segments(a, b).map(|(_, s)| i64::from(s.end - s.start)).sum();
        proptest::prop_assert_eq!(c.working_duration_between(a, b), slow);
        proptest::prop_assert_eq!(c.working_duration_between(b, a), -slow);
    }
}
