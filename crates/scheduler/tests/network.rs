//! Links, constraints, slack and cycles.
mod common;
use common::*;
use core_model::ConstraintType::*;
use core_model::LinkType::*;
use core_model::*;
use scheduler::{schedule, start_factors, ScheduleError};

#[test]
fn a_task_starts_with_the_project() {
    let mut p = tasks(&[2.0]);
    run(&mut p);
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-06 17:00");
}

#[test]
fn finish_to_start() {
    let mut p = tasks(&[2.0, 1.0]);
    fs(&mut p, 1, 2);
    run(&mut p);
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-07 17:00");
}

#[test]
fn start_to_start() {
    let mut p = tasks(&[3.0, 1.0]);
    link(&mut p, 1, 2, Ss, Lag::working(DAY));
    run(&mut p);
    assert_eq!(span(&p, 2), "01-06 08:00 > 01-06 17:00");
}

#[test]
fn finish_to_finish() {
    let mut p = tasks(&[3.0, 1.0]);
    link(&mut p, 1, 2, Ff, Lag::NONE);
    run(&mut p);
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-07 17:00");
}

#[test]
fn start_to_finish() {
    let mut p = tasks(&[1.0, 1.0]);
    constrain(&mut p, 1, Snet, "01-08 08:00");
    link(&mut p, 1, 2, Sf, Lag::NONE);
    run(&mut p);
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-07 17:00");
}

#[test]
fn positive_lag_is_working_time() {
    let mut p = tasks(&[1.0, 1.0]);
    link(&mut p, 1, 2, Fs, Lag::working(5 * DAY));
    run(&mut p);
    assert_eq!(span(&p, 2), "01-13 08:00 > 01-13 17:00");
}

#[test]
fn elapsed_lag_runs_through_the_weekend() {
    let mut p = tasks(&[5.0, 1.0]);
    link(&mut p, 1, 2, Fs, Lag::elapsed(2 * 1440));
    run(&mut p);
    assert_eq!(span(&p, 2), "01-12 08:00 > 01-12 17:00");
}

#[test]
fn negative_lag_overlaps() {
    let mut p = tasks(&[3.0, 2.0]);
    link(&mut p, 1, 2, Fs, Lag::working(-DAY));
    run(&mut p);
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-08 17:00");
    assert_eq!(slack(&p, 1).0, 0);
}

/// As in Microsoft Project (2026-12-26): only a task that nothing else holds is held by the start of the project.
#[test]
fn a_big_lead_goes_before_the_project_start() {
    let mut p = tasks(&[1.0, 1.0]);
    link(&mut p, 1, 2, Fs, Lag::working(-10 * DAY));
    run(&mut p);
    assert_eq!(span(&p, 2), "12-23 08:00 > 12-23 17:00");
}

#[test]
fn percent_lag_uses_the_predecessor() {
    let mut p = tasks(&[4.0, 1.0]);
    link(&mut p, 1, 2, Ss, Lag::percent(50));
    run(&mut p);
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-07 17:00");
}

#[test]
fn the_latest_link_wins() {
    let mut p = tasks(&[1.0, 4.0, 1.0]);
    fs(&mut p, 1, 3);
    fs(&mut p, 2, 3);
    run(&mut p);
    assert_eq!(span(&p, 3), "01-09 08:00 > 01-09 17:00");
}

#[test]
fn milestones_sit_at_the_end_of_the_day() {
    let mut p = tasks(&[1.0, 0.0, 1.0]);
    fs(&mut p, 1, 2);
    fs(&mut p, 2, 3);
    run(&mut p);
    assert_eq!(span(&p, 2), "01-05 17:00 > 01-05 17:00");
    assert_eq!(span(&p, 3), "01-06 08:00 > 01-06 17:00");
    assert!(p.tasks.iter().all(|t| t.calc.critical));
}

#[test]
fn elapsed_durations_ignore_the_calendar() {
    let mut p = tasks(&[1.0]);
    p.tasks[0].duration = Duration::elapsed(7 * 1440);
    run(&mut p);
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-12 08:00");
}

#[test]
fn slack_and_critical_path() {
    let mut p = tasks(&[2.0, 5.0, 1.0, 1.0]);
    for (a, b) in [(1, 3), (3, 4), (2, 4)] {
        fs(&mut p, a, b);
    }
    run(&mut p);
    // A(2) > C(1) > D against B(5) > D: the short branch has two days to spare.
    assert_eq!(slack(&p, 1), (2 * DAY, 0));
    assert_eq!(slack(&p, 3), (2 * DAY, 2 * DAY));
    let critical: Vec<bool> = p.tasks.iter().map(|t| t.calc.critical).collect();
    assert_eq!(critical, [false, true, false, true]);
}

#[test]
fn critical_limit_widens_the_path() {
    let mut p = tasks(&[2.0, 5.0]);
    p.properties.critical_slack_limit = 3 * DAY;
    run(&mut p);
    assert!(p.tasks[0].calc.critical);
}

#[test]
fn late_dates_come_from_the_backward_pass() {
    let mut p = tasks(&[1.0, 5.0]);
    run(&mut p);
    let c = &p.tasks[0].calc;
    assert_eq!((c.late_start, c.late_finish), (at("01-09 08:00"), at("01-09 17:00")));
}

#[test]
fn slack_with_start_to_start_and_finish_to_finish() {
    let mut p = tasks(&[1.0, 5.0, 1.0]);
    link(&mut p, 1, 2, Ss, Lag::NONE);
    link(&mut p, 3, 2, Ff, Lag::NONE);
    run(&mut p);
    assert_eq!(slack(&p, 1), (0, 0));
    assert_eq!(slack(&p, 3), (4 * DAY, 4 * DAY));
}

#[test]
fn as_late_as_possible_uses_free_time_only() {
    let mut p = tasks(&[1.0, 5.0, 1.0]);
    fs(&mut p, 1, 3);
    fs(&mut p, 2, 3);
    p.tasks[0].constraint = Alap;
    run(&mut p);
    assert_eq!(span(&p, 1), "01-09 08:00 > 01-09 17:00");
    assert_eq!(span(&p, 3), "01-12 08:00 > 01-12 17:00");
    assert!(p.tasks[0].calc.critical);
}

#[test]
fn start_no_earlier_than() {
    let mut p = tasks(&[1.0]);
    constrain(&mut p, 1, Snet, "01-07 08:00");
    run(&mut p);
    assert_eq!(span(&p, 1), "01-07 08:00 > 01-07 17:00");
}

#[test]
fn finish_no_earlier_than() {
    let mut p = tasks(&[2.0]);
    constrain(&mut p, 1, Fnet, "01-09 17:00");
    run(&mut p);
    assert_eq!(span(&p, 1), "01-08 08:00 > 01-09 17:00");
}

#[test]
fn must_start_on_beats_links_and_reports_it() {
    let mut p = tasks(&[3.0, 1.0]);
    fs(&mut p, 1, 2);
    constrain(&mut p, 2, Mso, "01-06 08:00");
    let report = schedule(&mut p).unwrap();
    assert_eq!(span(&p, 2), "01-06 08:00 > 01-06 17:00");
    assert_eq!(report.warnings.len(), 1);
    assert!(p.tasks[1].calc.conflict);
    assert_eq!(slack(&p, 1).0, -2 * DAY);
}

#[test]
fn must_finish_on() {
    let mut p = tasks(&[2.0]);
    constrain(&mut p, 1, Mfo, "01-14 17:00");
    run(&mut p);
    assert_eq!(span(&p, 1), "01-13 08:00 > 01-14 17:00");
}

#[test]
fn start_no_later_than_gives_negative_slack() {
    let mut p = tasks(&[3.0, 1.0]);
    fs(&mut p, 1, 2);
    constrain(&mut p, 2, Snlt, "01-07 08:00");
    let report = schedule(&mut p).unwrap();
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-07 17:00");
    assert_eq!((slack(&p, 1).0, report.warnings.len()), (-DAY, 1));
}

#[test]
fn finish_no_later_than_is_quiet_when_met() {
    let mut p = tasks(&[1.0, 5.0]);
    constrain(&mut p, 1, Fnlt, "01-07 17:00");
    let report = schedule(&mut p).unwrap();
    assert_eq!(slack(&p, 1).0, 2 * DAY);
    assert!(report.warnings.is_empty());
}

#[test]
fn finish_no_later_than_conflict() {
    let mut p = tasks(&[3.0, 2.0]);
    fs(&mut p, 1, 2);
    constrain(&mut p, 2, Fnlt, "01-08 17:00");
    assert_eq!(schedule(&mut p).unwrap().warnings.len(), 1);
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-08 17:00");
}

#[test]
fn deadlines_limit_slack_and_report_misses() {
    let mut p = tasks(&[2.0, 5.0]);
    p.tasks[0].deadline = Some(at("01-07 17:00"));
    p.tasks[1].deadline = Some(at("01-08 17:00"));
    run(&mut p);
    assert_eq!(slack(&p, 1).0, DAY);
    assert!(!p.tasks[0].calc.deadline_missed && p.tasks[1].calc.deadline_missed);
    assert_eq!(slack(&p, 2).0, -DAY);
}

/// Compared with Microsoft Project on 2026-12-26: a summary is where its tasks are, also when one of them waits as long as
/// it can, and what waits for the summary leaves that task the room it takes.
#[test]
fn a_summary_moves_with_a_task_as_late_as_possible() {
    // A of 4 days; summary B after it, with C of 2 days as late as possible; D of 15 days.
    let mut p = tasks(&[4.0, 1.0, 2.0, 15.0]);
    levels(&mut p, &[1, 1, 2, 1]);
    fs(&mut p, 1, 2);
    p.tasks[2].constraint = Alap;
    run(&mut p);
    assert_eq!(span(&p, 3), "01-22 08:00 > 01-23 17:00");
    assert_eq!(span(&p, 2), "01-22 08:00 > 01-23 17:00");

    // E of 1 day after the summary: C ends just before E, which stays where it was.
    let mut p = tasks(&[4.0, 1.0, 2.0, 15.0, 1.0]);
    levels(&mut p, &[1, 1, 2, 1, 1]);
    fs(&mut p, 1, 2);
    fs(&mut p, 2, 5);
    p.tasks[2].constraint = Alap;
    run(&mut p);
    assert_eq!(span(&p, 5), "01-13 08:00 > 01-13 17:00");
    assert_eq!(span(&p, 2), "01-09 08:00 > 01-12 17:00");
}

/// Compared with Microsoft Project on 2026-12-26: a link from a task of another plan to a summary holds the tasks under it.
#[test]
fn a_link_to_another_plan_on_a_summary_holds_its_tasks() {
    let mut p = tasks(&[1.0, 1.0]);
    levels(&mut p, &[1, 2]);
    p.tasks[0].outside = vec![OutsideLink {
        path: "other.mpp".into(),
        id: 2,
        name: "There".into(),
        kind: Fs,
        lag: Lag::working(DAY),
        start: at("01-07 08:00"),
        finish: at("01-09 17:00"),
    }];
    run(&mut p);
    assert_eq!(span(&p, 1), "01-13 08:00 > 01-13 17:00");
}

/// A phase of 3 and 2 days after each other, then 4 days and 1 day after each other, and 2 days on their own: a plan of
/// which one thing is changed at a time. The dates below are Microsoft Project's, of 2026-12-26.
fn studied() -> Project {
    let mut p = tasks(&[1.0, 3.0, 2.0, 4.0, 1.0, 2.0]);
    levels(&mut p, &[1, 2, 2, 1, 1, 1]);
    fs(&mut p, 2, 3);
    fs(&mut p, 4, 5);
    p
}
fn from_finish() -> Project {
    let mut p = studied();
    p.properties.schedule_from_finish = true;
    p.properties.finish = Some(at("03-27 17:00"));
    p
}
fn late(p: &Project, row: usize) -> String {
    let c = &p.tasks[row - 1].calc;
    format!("{} > {}", c.late_start.format("%m-%d %H:%M"), c.late_finish.format("%m-%d %H:%M"))
}

#[test]
fn a_deadline_on_a_summary_takes_the_place_of_the_plans_end() {
    let far = || Some(at("06-01 17:00"));
    let mut p = studied();
    p.tasks[0].deadline = far();
    run(&mut p);
    assert_eq!((late(&p, 3), slack(&p, 3)), ("05-29 08:00 > 06-01 17:00".into(), (101 * DAY, 101 * DAY)));
    assert_eq!((late(&p, 2), slack(&p, 2)), ("05-26 08:00 > 05-28 17:00".into(), (101 * DAY, 0)));
    assert_eq!((late(&p, 1), slack(&p, 1).0), ("05-26 08:00 > 06-01 17:00".into(), 101 * DAY));
    assert_eq!(slack(&p, 6).0, 3 * DAY);

    // The nearest of them counts, wherever it is.
    p.tasks[2].deadline = Some(at("05-01 17:00"));
    run(&mut p);
    assert_eq!(late(&p, 3), "04-30 08:00 > 05-01 17:00");
    p.tasks[2].predecessors.clear();
    p.tasks[2].outline_level = 3;
    for (outer, inner, end) in [("05-01", "06-01", "05-01"), ("06-01", "05-01", "05-01"), ("06-01", "01-08", "01-08")] {
        p.tasks[2].deadline = None;
        p.tasks[0].deadline = Some(at(&format!("{outer} 17:00")));
        p.tasks[1].deadline = Some(at(&format!("{inner} 17:00")));
        run(&mut p);
        assert!(late(&p, 3).ends_with(&format!("{end} 17:00")), "{}", late(&p, 3));
    }

    // One of its own that is later than the end gives a task nothing, and a link still holds it.
    let mut p = studied();
    p.tasks[5].deadline = far();
    run(&mut p);
    assert_eq!((late(&p, 6), slack(&p, 6).0), ("01-08 08:00 > 01-09 17:00".into(), 3 * DAY));
    p.tasks[0].deadline = far();
    fs(&mut p, 1, 6);
    run(&mut p);
    assert_eq!(late(&p, 3), "01-08 08:00 > 01-09 17:00");

    // As late as possible is then after the end of the plan, which stays where it is.
    let mut p = studied();
    p.tasks[0].deadline = far();
    p.tasks[2].constraint = Alap;
    let report = schedule(&mut p).unwrap();
    assert_eq!(span(&p, 3), "05-29 08:00 > 06-01 17:00");
    assert_eq!(report.finish, at("01-09 17:00"));
}

#[test]
fn a_plan_from_its_finish_puts_tasks_as_late_as_their_dates_allow() {
    let mut p = from_finish();
    p.tasks[5].deadline = Some(at("06-01 17:00"));
    run(&mut p);
    assert_eq!((span(&p, 6), late(&p, 6)), ("03-23 08:00 > 03-24 17:00".into(), "05-29 08:00 > 06-01 17:00".into()));
    assert_eq!(slack(&p, 6), (49 * DAY, 49 * DAY));
    p.tasks[5].constraint = Alap;
    run(&mut p);
    assert_eq!((span(&p, 6), slack(&p, 6)), ("05-29 08:00 > 06-01 17:00".into(), (49 * DAY, 0)));
    // What such a task waits for may end after the plan too.
    p.tasks[2].constraint = Alap;
    p.tasks[2].deadline = Some(at("06-01 17:00"));
    let report = schedule(&mut p).unwrap();
    assert_eq!((late(&p, 2), slack(&p, 2)), ("05-26 08:00 > 05-28 17:00".into(), (46 * DAY, 46 * DAY)));
    assert_eq!(report.finish, at("03-27 17:00"));
    p.tasks[5].deadline = Some(at("03-26 17:00"));
    run(&mut p);
    assert_eq!((span(&p, 6), slack(&p, 6)), ("03-25 08:00 > 03-26 17:00".into(), (2 * DAY, 0)));

    for (kind, date, dates, room) in [
        (Snet, "03-24 08:00", "03-26 08:00 > 03-27 17:00", 2),
        (Fnet, "03-25 17:00", "03-26 08:00 > 03-27 17:00", 2),
        (Snlt, "03-24 08:00", "03-24 08:00 > 03-25 17:00", 1),
        (Fnlt, "03-25 17:00", "03-24 08:00 > 03-25 17:00", 1),
        (Mso, "03-24 08:00", "03-24 08:00 > 03-25 17:00", 0),
        (Snet, "03-18 08:00", "03-26 08:00 > 03-27 17:00", 3),
        (Snet, "03-30 08:00", "03-30 08:00 > 03-31 17:00", 0),
    ] {
        let mut p = from_finish();
        constrain(&mut p, 6, kind, date);
        run(&mut p);
        assert_eq!((span(&p, 6).as_str(), slack(&p, 6)), (dates, (room * DAY, 0)), "{kind:?}");
    }
}

#[test]
fn a_link_or_a_date_can_put_a_task_before_the_project_starts() {
    let start_of = |p: &mut Project, row: usize| {
        run(p);
        let whole = start_factors(p, p.tasks[row - 1].uid).unwrap();
        assert!(!whole.project_start || p.tasks[row - 1].calc.start == p.properties.start);
        span(p, row)
    };
    let days = |n: i64| Lag::working(n * DAY);
    let year = |text: &str| text.replace("2025-", "");
    for (from, kind, lag, dates) in [
        (4, Fs, -6, "01-01 08:00 > 01-02 17:00"),
        (1, Ss, -2, "01-01 08:00 > 01-02 17:00"),
        (4, Ss, -2, "01-01 08:00 > 01-02 17:00"),
    ] {
        let mut p = studied();
        link(&mut p, from, 6, kind, days(lag));
        assert_eq!(year(&start_of(&mut p, 6)), dates);
    }
    // Not from finish to finish.
    let mut p = studied();
    link(&mut p, 6, 1, Ff, days(-1));
    link(&mut p, 6, 5, Ff, Lag::NONE);
    p.tasks[4].predecessors.remove(0);
    p.tasks[4].duration.minutes = 4 * DAY;
    assert_eq!(start_of(&mut p, 5), "01-05 08:00 > 01-08 17:00");
    // The latest of two links, and of a link and a date.
    let mut p = studied();
    link(&mut p, 4, 6, Ss, days(-2));
    link(&mut p, 2, 6, Ss, days(-1));
    assert_eq!(start_of(&mut p, 6), "01-02 08:00 > 01-05 17:00");
    let mut p = studied();
    link(&mut p, 4, 6, Ss, days(-3));
    constrain(&mut p, 6, Snet, "01-01 08:00");
    assert_eq!(start_of(&mut p, 6), "01-01 08:00 > 01-02 17:00");
    // A date alone, of the task or of the summary above it.
    let mut p = studied();
    constrain(&mut p, 6, Fnet, "01-02 17:00");
    assert_eq!(start_of(&mut p, 6), "01-01 08:00 > 01-02 17:00");
    let mut p = studied();
    constrain(&mut p, 1, Snet, "01-01 08:00");
    assert_eq!(start_of(&mut p, 2), "01-01 08:00 > 01-05 17:00");
    // A link on the summary moves all in it.
    let mut p = studied();
    link(&mut p, 4, 1, Ss, days(-2));
    run(&mut p);
    assert_eq!((span(&p, 1), span(&p, 3)), ("01-01 08:00 > 01-07 17:00".into(), "01-06 08:00 > 01-07 17:00".into()));
    // In a plan from its finish, the start that comes out holds.
    let mut p = from_finish();
    link(&mut p, 4, 6, Ss, days(-2));
    run(&mut p);
    assert_eq!(span(&p, 6), "03-23 08:00 > 03-24 17:00");
}

#[test]
fn work_flows_around_a_holiday() {
    let mut p = tasks(&[3.0, 1.0]);
    fs(&mut p, 1, 2);
    p.calendars[0].exceptions.push(CalendarException::holiday("H", date("01-07"), date("01-08")));
    run(&mut p);
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-09 17:00");
    assert_eq!(span(&p, 2), "01-12 08:00 > 01-12 17:00");
}

#[test]
fn a_task_calendar_overrides_the_project() {
    let mut p = tasks(&[3.0]);
    p.tasks[0].calendar_uid = Some(2);
    run(&mut p);
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-06 08:00");
}

#[test]
fn manual_tasks_stay_put() {
    let mut p = tasks(&[3.0, 2.0, 1.0]);
    fs(&mut p, 1, 2);
    fs(&mut p, 2, 3);
    p.tasks[1].mode = TaskMode::Manual;
    p.tasks[1].manual_start = Some(at("01-06 08:00"));
    let report = schedule(&mut p).unwrap();
    assert_eq!(span(&p, 2), "01-06 08:00 > 01-07 17:00");
    assert_eq!(span(&p, 3), "01-08 08:00 > 01-08 17:00");
    assert_eq!(report.warnings.len(), 1);
}

#[test]
fn inactive_tasks_hold_nobody_up() {
    let mut p = tasks(&[5.0, 1.0]);
    fs(&mut p, 1, 2);
    p.tasks[0].active = false;
    let report = schedule(&mut p).unwrap();
    assert_eq!(span(&p, 2), "01-05 08:00 > 01-05 17:00");
    assert_eq!(report.finish, at("01-05 17:00"));
}

#[test]
fn actual_start_overrides_the_plan() {
    let mut p = tasks(&[2.0, 1.0]);
    fs(&mut p, 1, 2);
    p.tasks[0].actual_start = Some(at("01-07 08:00"));
    p.tasks[0].percent_complete = 50.0;
    run(&mut p);
    assert_eq!(span(&p, 1), "01-07 08:00 > 01-08 17:00");
    assert_eq!(span(&p, 2), "01-09 08:00 > 01-09 17:00");
}

#[test]
fn a_begun_successor_holds_its_predecessor_until_it_resumes() {
    // As Microsoft Project saves it: B is a quarter done, so the 18 hours it has left must go on
    // by Monday 15:00, and A may finish as late as that.
    let mut p = tasks(&[5.0, 3.0]);
    fs(&mut p, 1, 2);
    p.tasks[0].percent_complete = 75.0;
    p.tasks[1].percent_complete = 25.0;
    run(&mut p);
    let a = &p.tasks[0].calc;
    assert_eq!(a.late_finish, at("01-12 15:00"));
    assert_eq!(slack(&p, 1), (360, 0));
    assert!(!a.critical);
    assert!(p.tasks[1].calc.critical);
}

#[test]
fn a_begun_successor_with_time_left_holds_it_only_until_what_is_done() {
    // As in Microsoft Project, in its test file `phase-set`: B is 30 % done and could end two days later, but what is done of it
    // cannot be done again. A was to end before it.
    let mut p = tasks(&[1.0, 2.0, 5.0]);
    fs(&mut p, 1, 2);
    p.tasks[1].percent_complete = 30.0;
    p.tasks[1].actual_start = Some(at("01-06 08:00"));
    run(&mut p);
    assert_eq!(p.tasks[0].calc.late_finish, at("01-06 13:48"));
    assert_eq!((slack(&p, 1).0, slack(&p, 2).0), (288, 2 * DAY));
    // By a link from start to start too, a day later; and not once A has begun itself.
    p.tasks[1].predecessors[0] = Dependency::new(p.tasks[0].uid, LinkType::Ss, Lag::working(DAY));
    run(&mut p);
    assert_eq!(p.tasks[0].calc.late_start, at("01-05 13:48"));
    p.tasks[0].percent_complete = 10.0;
    run(&mut p);
    assert_eq!(p.tasks[0].calc.late_finish, at("01-09 17:00"));
}

#[test]
fn a_finished_successor_holds_nothing_back() {
    let mut p = tasks(&[2.0, 1.0, 5.0]);
    fs(&mut p, 1, 2);
    p.tasks[0].percent_complete = 50.0;
    p.tasks[1].percent_complete = 100.0;
    run(&mut p);
    assert_eq!(p.tasks[0].calc.late_finish, at("01-09 17:00"));
    assert_eq!(slack(&p, 1), (3 * DAY, 3 * DAY));
    assert!(!p.tasks[0].calc.critical);
}

#[test]
fn a_finished_phase_was_late_when_it_finished() {
    let mut p = tasks(&[0.0, 1.0, 1.0, 5.0]);
    levels(&mut p, &[1, 2, 2, 1]);
    fs(&mut p, 2, 3);
    fs(&mut p, 1, 4);
    p.tasks[1].percent_complete = 100.0;
    p.tasks[2].percent_complete = 100.0;
    run(&mut p);
    let phase = &p.tasks[0].calc;
    assert_eq!(phase.finish, at("01-06 17:00"));
    assert_eq!((phase.late_start, phase.late_finish), (phase.start, phase.finish));
}

#[test]
fn finished_tasks_are_not_critical() {
    let mut p = tasks(&[2.0, 1.0]);
    fs(&mut p, 1, 2);
    p.tasks[0].percent_complete = 100.0;
    run(&mut p);
    assert!(!p.tasks[0].calc.critical && p.tasks[1].calc.critical);
}

#[test]
fn scheduling_from_the_finish() {
    let mut p = tasks(&[2.0, 3.0, 1.0]);
    fs(&mut p, 1, 2);
    p.properties.schedule_from_finish = true;
    p.properties.finish = Some(at("01-30 17:00"));
    for t in &mut p.tasks {
        t.constraint = Alap;
    }
    let report = schedule(&mut p).unwrap();
    assert_eq!(span(&p, 1), "01-26 08:00 > 01-27 17:00");
    assert_eq!(span(&p, 2), "01-28 08:00 > 01-30 17:00");
    assert_eq!(span(&p, 3), "01-30 08:00 > 01-30 17:00");
    assert_eq!((report.start, report.finish), (at("01-26 08:00"), at("01-30 17:00")));
}

#[test]
fn a_loop_is_reported_with_its_path() {
    let mut p = tasks(&[1.0, 1.0, 1.0, 1.0]);
    for (a, b) in [(1, 2), (2, 3), (3, 2), (3, 4)] {
        fs(&mut p, a, b);
    }
    let before = p.clone();
    let Err(ScheduleError::Cycle { path }) = schedule(&mut p) else { panic!("no cycle") };
    let names: Vec<&str> = path.iter().map(|(_, n)| n.as_str()).collect();
    assert!(names == ["B", "C", "B"] || names == ["C", "B", "C"], "{names:?}");
    assert_eq!(p, before);
}

#[test]
fn a_loop_through_a_summary_is_found() {
    let mut p = tasks(&[1.0, 1.0, 1.0]);
    levels(&mut p, &[1, 2, 1]);
    fs(&mut p, 1, 3);
    fs(&mut p, 3, 2);
    assert!(matches!(schedule(&mut p), Err(ScheduleError::Cycle { .. })));
}

#[test]
fn an_unknown_predecessor_is_an_error() {
    let mut p = tasks(&[1.0]);
    p.tasks[0].predecessors.push(Dependency::fs(999));
    assert_eq!(schedule(&mut p), Err(ScheduleError::UnknownTask(999)));
}

#[test]
fn an_empty_project_schedules() {
    let mut p = tasks(&[]);
    let r = schedule(&mut p).unwrap();
    assert_eq!((r.start, r.finish), (at("01-05 08:00"), at("01-05 08:00")));
}

/// What decides a task's start: the latest of what its links, the summaries above it, its own
/// constraint and the project ask.
#[test]
fn the_start_of_a_task_is_traced_to_what_decides_it() {
    let mut p = tasks(&[2.0, 4.0, 1.0, 1.0, 1.0, 1.0]);
    levels(&mut p, &[1, 1, 1, 1, 2, 1]);
    fs(&mut p, 1, 3);
    fs(&mut p, 2, 3);
    fs(&mut p, 1, 4);
    constrain(&mut p, 6, Snet, "01-14 08:00");
    link(&mut p, 1, 6, Ss, Lag::NONE);
    run(&mut p);
    let u: Vec<Uid> = p.tasks.iter().map(|t| t.uid).collect();

    // Nothing holds the first task.
    let f = start_factors(&p, u[0]).unwrap();
    assert!(f.project_start && f.links.is_empty() && f.allowed.is_none() && !f.constraint);

    // Of two predecessors, the one that ends last decides.
    let f = start_factors(&p, u[2]).unwrap();
    let driving: Vec<Uid> = f.links.iter().filter(|l| l.driving).map(|l| l.link.predecessor).collect();
    assert_eq!(driving, [u[1]]);
    assert_eq!(f.links.len(), 2);
    assert_eq!(f.allowed, Some(at("01-09 08:00")));
    // The link ends on Thursday evening; the start is moved on to Friday morning.
    assert_eq!(f.moved_from, Some(at("01-08 17:00")));
    assert!(!f.project_start && !f.constraint && !f.late);

    // A link on a summary holds the task under it, and says which task carries it.
    let f = start_factors(&p, u[4]).unwrap();
    assert_eq!(f.links.len(), 1);
    assert!(f.links[0].driving);
    assert_eq!(f.links[0].on, u[3]);

    // A date constraint later than the link decides, and the link does not.
    let f = start_factors(&p, u[5]).unwrap();
    assert!(f.constraint && !f.links[0].driving && !f.project_start);
    assert_eq!(f.allowed, Some(at("01-05 08:00")));

    // A summary's "start no earlier than" decides for its subtasks.
    constrain(&mut p, 4, Snet, "01-12 08:00");
    run(&mut p);
    let f = start_factors(&p, u[4]).unwrap();
    assert_eq!(f.summaries, [u[3]]);
    assert!(!f.links[0].driving);

    // "Must start on" decides alone, whatever the links say.
    constrain(&mut p, 3, Mso, "01-20 08:00");
    run(&mut p);
    let f = start_factors(&p, u[2]).unwrap();
    assert!(f.constraint && f.links.iter().all(|l| !l.driving));

    // As late as possible: later than anything asks.
    p.tasks[0].constraint = Alap;
    run(&mut p);
    assert!(start_factors(&p, u[0]).unwrap().late);

    // A task scheduled by hand: only what its links would allow.
    p.tasks[2].constraint = Asap;
    p.tasks[2].mode = TaskMode::Manual;
    p.tasks[2].manual_start = Some(at("01-05 08:00"));
    run(&mut p);
    let f = start_factors(&p, u[2]).unwrap();
    assert!(f.allowed.is_some_and(|a| a > at("01-05 08:00")) && !f.project_start);
    assert!(p.tasks[2].calc.conflict);
}

#[test]
fn the_task_path_follows_links_and_knows_which_decide() {
    // A (2 days) and B (4 days) before C; D and E after C, E held back by a date of its own;
    // F stands alone.
    let mut p = tasks(&[2.0, 4.0, 1.0, 1.0, 1.0, 3.0]);
    fs(&mut p, 1, 3);
    fs(&mut p, 2, 3);
    fs(&mut p, 3, 4);
    fs(&mut p, 3, 5);
    constrain(&mut p, 5, ConstraintType::Snet, "02-02 08:00");
    run(&mut p);
    let uid = |row: usize| p.tasks[row - 1].uid;
    let path = |row: usize| scheduler::task_path(&p, uid(row)).unwrap();
    let rows = |uids: &[Uid]| -> Vec<usize> { uids.iter().map(|u| p.index_of(*u).unwrap() + 1).collect() };
    let c = path(3);
    assert_eq!((rows(&c.predecessors), rows(&c.driving)), (vec![1, 2], vec![2]));
    assert_eq!((rows(&c.successors), rows(&c.driven)), (vec![4, 5], vec![4]));
    // Further back and further on: D hangs on C, which hangs on B.
    let d = path(4);
    assert_eq!((rows(&d.predecessors), rows(&d.driving)), (vec![1, 2, 3], vec![2, 3]));
    assert!(d.successors.is_empty() && d.driven.is_empty());
    let (a, b) = (path(1), path(2));
    assert_eq!((rows(&a.successors), rows(&a.driven)), (vec![3, 4, 5], vec![]));
    assert_eq!((rows(&b.successors), rows(&b.driven)), (vec![3, 4, 5], vec![3, 4]));
    assert_eq!(path(6), scheduler::TaskPath::default());
    assert!(scheduler::task_path(&p, 9999).is_err());
    // A task scheduled by hand still comes after C, but no link decides where it is.
    let mut p = p.clone();
    p.tasks[3].mode = TaskMode::Manual;
    p.tasks[3].manual_start = Some(at("03-02 08:00"));
    run(&mut p);
    let c = scheduler::task_path(&p, p.tasks[2].uid).unwrap();
    assert_eq!((c.successors.len(), c.driven.len()), (2, 0));
    let d = scheduler::task_path(&p, p.tasks[3].uid).unwrap();
    assert_eq!((d.predecessors.len(), d.driving.len()), (3, 0));
}

#[test]
fn the_task_path_goes_through_a_link_on_a_summary() {
    // Phase with X (1 day) and Y (3 days); Z comes after the phase.
    let mut p = tasks(&[1.0, 1.0, 3.0, 1.0]);
    levels(&mut p, &[1, 2, 2, 1]);
    fs(&mut p, 1, 4);
    run(&mut p);
    let path = |row: usize| scheduler::task_path(&p, p.tasks[row - 1].uid).unwrap();
    let rows = |uids: &[Uid]| -> Vec<usize> { uids.iter().map(|u| p.index_of(*u).unwrap() + 1).collect() };
    // Z comes after the phase and both tasks in it; Y, which ends the phase, decides.
    let z = path(4);
    assert_eq!((rows(&z.predecessors), rows(&z.driving)), (vec![1, 2, 3], vec![1, 3]));
    let (x, y) = (path(2), path(3));
    assert_eq!((rows(&x.successors), rows(&x.driven)), (vec![4], vec![]));
    assert_eq!((rows(&y.successors), rows(&y.driven)), (vec![4], vec![4]));
    // The phase itself: what comes after it, decided by it.
    let phase = path(1);
    assert_eq!((rows(&phase.successors), rows(&phase.driven)), (vec![4], vec![4]));
    assert!(phase.predecessors.is_empty());
}

#[test]
fn a_milestone_stands_on_the_date_it_was_given_also_on_a_day_off() {
    use ConstraintType::*;
    // As in Microsoft Project, in its test files `stone-*`: a Saturday, an evening, and the middle of lunch.
    for (kind, when) in [(Snet, "01-10 10:00"), (Mso, "01-10 10:00"), (Fnet, "01-10 10:00"), (Snet, "01-12 20:00"), (Snet, "01-12 12:30")] {
        let mut p = tasks(&[0.0, 10.0]);
        constrain(&mut p, 1, kind, when);
        run(&mut p);
        assert_eq!(span(&p, 1), format!("{when} > {when}"), "{kind:?}");
        assert!(p.tasks[0].calc.total_slack >= 0);
    }
    // A task with a length waits for the next working day.
    let mut p = tasks(&[1.0]);
    constrain(&mut p, 1, Snet, "01-10 10:00");
    run(&mut p);
    assert_eq!(span(&p, 1), "01-12 08:00 > 01-12 17:00");
}

#[test]
fn a_milestone_stands_where_its_links_put_it_also_on_a_day_off() {
    // As in Microsoft Project, in its test file `milestones-off`: two days of 24 hours from Friday evening.
    let mut p = tasks(&[5.0, 0.0, 0.0, 0.0, 1.0, 1.0]);
    p.tasks[1].duration = Duration { elapsed: true, ..Duration::working(2 * 1440) };
    for (a, b) in [(1, 2), (2, 3), (2, 5), (3, 6)] {
        fs(&mut p, a, b);
    }
    link(&mut p, 2, 4, LinkType::Fs, Lag::working(DAY));
    run(&mut p);
    assert_eq!(span(&p, 3), "01-11 17:00 > 01-11 17:00");
    // A working day after that, and a task after the milestone: from Monday on.
    assert_eq!(span(&p, 4), "01-12 17:00 > 01-12 17:00");
    assert_eq!((span(&p, 5), span(&p, 6)), ("01-12 08:00 > 01-12 17:00".into(), "01-12 08:00 > 01-12 17:00".into()));
    let why = start_factors(&p, p.tasks[2].uid).unwrap();
    assert!(why.moved_from.is_none() && why.links[0].driving);
}

#[test]
fn a_percent_lag_goes_by_how_long_a_finished_task_was() {
    let mut p = tasks(&[4.0, 1.0]);
    link(&mut p, 1, 2, LinkType::Fs, Lag::percent(50));
    p.tasks[0].percent_complete = 100.0;
    p.tasks[0].actual_start = Some(at("01-05 08:00"));
    p.tasks[0].actual_finish = Some(at("01-08 17:00"));
    run(&mut p);
    assert_eq!(span(&p, 2), "01-13 08:00 > 01-13 17:00");
    // Two of its days are free afterwards, so it took two days, and half of that is one.
    p.calendars[0].exceptions.push(CalendarException::holiday("Closed", date("01-06"), date("01-07")));
    run(&mut p);
    assert_eq!(p.tasks[0].calc.duration, 2 * DAY);
    assert_eq!(span(&p, 2), "01-12 08:00 > 01-12 17:00");
}

#[test]
fn what_has_begun_stays_where_it_began_when_that_becomes_a_day_off() {
    let mut p = tasks(&[2.0]);
    p.tasks[0].actual_start = Some(at("01-06 08:00"));
    p.tasks[0].percent_complete = 50.0;
    let day = date("01-06");
    p.calendars[0].exceptions.push(CalendarException::holiday("Closed", day, day));
    run(&mut p);
    assert_eq!(span(&p, 1), "01-06 08:00 > 01-08 17:00");
}

/// As Microsoft Project does it, seen on 2026-12-28 with the test plan opx-manual-summary.
#[test]
fn a_summary_scheduled_by_hand_keeps_its_dates_and_holds_what_is_under_it() {
    // A; B by hand, with C after A, D and E in it; F after B.
    let mut p = tasks(&[3.0, 2.0, 1.0, 4.0, 1.0, 1.0]);
    levels(&mut p, &[1, 1, 2, 2, 2, 1]);
    (p.tasks[1].mode, p.tasks[1].manual_start) = (TaskMode::Manual, Some(at("01-12 08:00")));
    fs(&mut p, 1, 2);
    fs(&mut p, 1, 3);
    fs(&mut p, 2, 6);
    constrain(&mut p, 5, Snet, "01-06 08:00");
    run(&mut p);
    assert_eq!(span(&p, 2), "01-12 08:00 > 01-13 17:00");
    assert_eq!(p.tasks[1].calc.duration, 2 * DAY);
    // The link of C would let it begin on the 8th, but B begins on the 12th. A date of its own counts more.
    assert_eq!(span(&p, 3), "01-12 08:00 > 01-12 17:00");
    assert_eq!(span(&p, 4), "01-12 08:00 > 01-15 17:00");
    assert_eq!(span(&p, 5), "01-06 08:00 > 01-06 17:00");
    // What follows the summary goes by its own end, and D is free to go on after that.
    assert_eq!(span(&p, 6), "01-14 08:00 > 01-14 17:00");
    let why = start_factors(&p, p.tasks[3].uid).unwrap();
    assert_eq!((why.summaries, why.project_start), (vec![p.tasks[1].uid], false));
    // A link to such a summary holds neither it nor what is under it.
    p.tasks[1].manual_start = Some(at("01-05 08:00"));
    run(&mut p);
    assert_eq!((span(&p, 2).as_str(), span(&p, 4).as_str()), ("01-05 08:00 > 01-06 17:00", "01-05 08:00 > 01-08 17:00"));
    // The one above it goes from the first to the last of all of them, and the plan ends no earlier than it does.
    levels(&mut p, &[1, 2, 3, 3, 3, 1]);
    p.tasks[0].predecessors.clear();
    p.tasks.iter_mut().for_each(|t| t.predecessors.clear());
    p.tasks[1].manual_finish = Some(at("01-23 17:00"));
    let end = schedule(&mut p).unwrap().finish;
    assert_eq!((span(&p, 1).as_str(), end), ("01-05 08:00 > 01-23 17:00", at("01-23 17:00")));
}
