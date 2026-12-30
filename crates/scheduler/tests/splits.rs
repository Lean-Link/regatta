//! Tasks that stop for a while and go on later.
mod common;
use common::*;
use core_model::*;
use scheduler::*;

/// `"01-05 08:00 > 01-06 17:00, 01-08 08:00 > 01-12 17:00"`.
fn parts(p: &Project, row: usize) -> String {
    let shown: Vec<String> = p.tasks[row - 1]
        .parts()
        .iter()
        .map(|x| format!("{} > {}", x.start.format("%m-%d %H:%M"), x.finish.format("%m-%d %H:%M")))
        .collect();
    shown.join(", ")
}

fn split(p: &mut Project, row: usize, after_days: f64, gap_days: f64) {
    let s = Split::new((after_days * DAY as f64) as i64, (gap_days * DAY as f64) as i64);
    p.tasks[row - 1].splits.push(s);
}

#[test]
fn a_split_task_stops_and_goes_on_later() {
    // Five days of work: Monday and Tuesday, Wednesday off, then Thursday, Friday and Monday.
    let mut p = tasks(&[5.0, 1.0]);
    split(&mut p, 1, 2.0, 1.0);
    fs(&mut p, 1, 2);
    run(&mut p);
    assert_eq!(parts(&p, 1), "01-05 08:00 > 01-06 17:00, 01-08 08:00 > 01-12 17:00");
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-12 17:00");
    let c = &p.tasks[0].calc;
    assert_eq!((c.duration, c.total_slack, c.critical), (5 * DAY, 0, true));
    assert_eq!((c.late_start, c.late_finish), (c.start, c.finish));
    assert_eq!(span(&p, 2), "01-13 08:00 > 01-13 17:00");
    // A task in one piece has no parts of its own.
    assert!(p.tasks[1].calc.parts.is_empty());
    assert_eq!(parts(&p, 2), "01-13 08:00 > 01-13 17:00");
}

#[test]
fn a_break_is_counted_in_working_time_and_moves_with_the_task() {
    // Stops on Thursday evening for a day: Friday is idle, and the weekend is not a break.
    let mut p = tasks(&[1.0, 5.0]);
    split(&mut p, 2, 4.0, 1.0);
    run(&mut p);
    assert_eq!(parts(&p, 2), "01-05 08:00 > 01-08 17:00, 01-12 08:00 > 01-12 17:00");
    // Behind a one-day task everything is a day later, and the break is still one working day.
    fs(&mut p, 1, 2);
    run(&mut p);
    assert_eq!(parts(&p, 2), "01-06 08:00 > 01-09 17:00, 01-13 08:00 > 01-13 17:00");
}

#[test]
fn several_splits_and_a_break_in_the_middle_of_a_day() {
    let mut p = tasks(&[3.0]);
    split(&mut p, 1, 0.5, 0.5);
    split(&mut p, 1, 2.0, 2.0);
    run(&mut p);
    assert_eq!(
        parts(&p, 1),
        "01-05 08:00 > 01-05 12:00, 01-06 08:00 > 01-07 12:00, 01-09 13:00 > 01-12 12:00"
    );
}

#[test]
fn a_task_with_an_elapsed_duration_breaks_in_plain_time() {
    let mut p = tasks(&[1.0]);
    p.tasks[0].duration = Duration::elapsed(4 * 1440);
    p.tasks[0].splits.push(Split::new(1440, 2 * 1440));
    run(&mut p);
    assert_eq!(parts(&p, 1), "01-05 08:00 > 01-06 08:00, 01-08 08:00 > 01-11 08:00");
    // Its work is listed in days of the clock from the moment each part begins, and it can go on
    // at any moment.
    let t = &p.tasks[0];
    let days: Vec<_> = stretches(&p, t).unwrap().iter().map(|d| (d.start, d.minutes, d.last, d.whole)).collect();
    assert_eq!(
        days,
        [
            (at("01-05 08:00"), 1440, true, true),
            (at("01-08 08:00"), 1440, false, true),
            (at("01-09 08:00"), 1440, false, true),
            (at("01-10 08:00"), 1440, true, true),
        ]
    );
    assert_eq!(next_work(&p, t, at("01-10 20:00")).unwrap(), at("01-10 20:00"));
}

#[test]
fn a_split_past_the_end_of_the_work_does_nothing() {
    let mut p = tasks(&[2.0, 0.0, 3.0]);
    split(&mut p, 1, 2.0, 1.0);
    split(&mut p, 2, 1.0, 1.0);
    // A summary is as long as its subtasks.
    split(&mut p, 2, 2.0, 1.0);
    levels(&mut p, &[1, 1, 2]);
    run(&mut p);
    assert_eq!(parts(&p, 1), "01-05 08:00 > 01-06 17:00");
    assert_eq!(parts(&p, 2), "01-05 08:00 > 01-07 17:00");
    assert!(p.tasks.iter().all(|t| t.calc.parts.is_empty()));
}

#[test]
fn links_and_limits_count_back_over_the_break() {
    // B must finish with A, so it is laid out backwards from A's finish, break and all.
    let mut p = tasks(&[10.0, 3.0, 3.0]);
    split(&mut p, 2, 1.0, 2.0);
    link(&mut p, 1, 2, LinkType::Ff, Lag::NONE);
    // C must finish on a Friday.
    split(&mut p, 3, 2.0, 1.0);
    constrain(&mut p, 3, ConstraintType::Mfo, "01-16 17:00");
    run(&mut p);
    assert_eq!(parts(&p, 2), "01-12 08:00 > 01-12 17:00, 01-15 08:00 > 01-16 17:00");
    assert_eq!(parts(&p, 3), "01-13 08:00 > 01-14 17:00, 01-16 08:00 > 01-16 17:00");
    // C has room until the project ends, measured from its last part.
    assert_eq!(p.tasks[2].calc.total_slack, 0);
    assert_eq!(p.tasks[0].calc.late_finish, at("01-16 17:00"));
}

#[test]
fn slack_of_a_split_task_is_measured_at_both_ends() {
    let mut p = tasks(&[10.0, 3.0]);
    split(&mut p, 2, 1.0, 2.0);
    run(&mut p);
    let c = &p.tasks[1].calc;
    // Five days from start to finish with the break; ten days are there.
    assert_eq!((c.finish, c.late_finish), (at("01-09 17:00"), at("01-16 17:00")));
    assert_eq!((c.late_start, c.total_slack), (at("01-12 08:00"), 5 * DAY));
}

#[test]
fn no_work_or_cost_falls_in_the_break() {
    let mut p = tasks(&[4.0, 1.0]);
    split(&mut p, 1, 1.0, 2.0);
    let ana = person(&mut p, "Ana", 10.0);
    assign(&mut p, 1, ana, 1.0);
    assign(&mut p, 2, ana, 1.0);
    // The other task fits into the break, so nobody is booked twice.
    constrain(&mut p, 2, ConstraintType::Snet, "01-06 08:00");
    p.tasks[0].percent_complete = 50.0;
    run(&mut p);
    assert_eq!(parts(&p, 1), "01-05 08:00 > 01-05 17:00, 01-08 08:00 > 01-12 17:00");
    let days: Vec<String> = daily_work(&p)
        .unwrap()
        .iter()
        .filter(|d| d.task == p.tasks[0].uid)
        .map(|d| format!("{} {} {}", d.date.format("%m-%d"), d.minutes, d.actual_minutes))
        .collect();
    assert_eq!(days, ["01-05 480 480", "01-08 480 480", "01-09 480 0", "01-12 480 0"]);
    assert!(overallocations(&p).unwrap().is_empty());
    assert!(!p.tasks[0].calc.overallocated);
    // On a day of the first part the two would clash.
    constrain(&mut p, 2, ConstraintType::Snet, "01-08 08:00");
    run(&mut p);
    assert!(!overallocations(&p).unwrap().is_empty());
}

#[test]
fn a_reported_finish_ends_the_last_part() {
    let mut p = tasks(&[4.0]);
    split(&mut p, 1, 1.0, 1.0);
    p.tasks[0].actual_start = Some(at("01-05 08:00"));
    p.tasks[0].actual_finish = Some(at("01-08 17:00"));
    p.tasks[0].percent_complete = 100.0;
    run(&mut p);
    assert_eq!(parts(&p, 1), "01-05 08:00 > 01-05 17:00, 01-07 08:00 > 01-08 17:00");
    // Three days were worked, not four.
    assert_eq!(p.tasks[0].calc.duration, 3 * DAY);
    // Finished before the second part could begin: one piece.
    p.tasks[0].actual_finish = Some(at("01-06 12:00"));
    run(&mut p);
    assert_eq!(parts(&p, 1), "01-05 08:00 > 01-06 12:00");
    assert!(p.tasks[0].calc.parts.is_empty());
}

#[test]
fn work_that_has_begun_holds_its_predecessor_until_it_goes_on() {
    // B is half done and stopped exactly there; its other half waits a week.
    let mut p = tasks(&[1.0, 4.0]);
    link(&mut p, 1, 2, LinkType::Fs, Lag::NONE);
    p.tasks[0].constraint = ConstraintType::Snet;
    p.tasks[0].constraint_date = Some(at("01-05 08:00"));
    p.tasks[1].actual_start = Some(at("01-05 08:00"));
    p.tasks[1].percent_complete = 50.0;
    split(&mut p, 2, 2.0, 5.0);
    run(&mut p);
    assert_eq!(parts(&p, 2), "01-05 08:00 > 01-06 17:00, 01-14 08:00 > 01-15 17:00");
    // A can slip until B's remaining work goes on.
    assert_eq!(p.tasks[0].calc.late_finish, at("01-13 17:00"));
}

#[test]
fn moments_and_places_in_the_work_agree() {
    let mut p = tasks(&[5.0]);
    split(&mut p, 1, 2.0, 1.0);
    split(&mut p, 1, 3.0, 3.0);
    run(&mut p);
    let t = &p.tasks[0];
    assert_eq!(parts(&p, 1), "01-05 08:00 > 01-06 17:00, 01-08 08:00 > 01-08 17:00, 01-14 08:00 > 01-15 17:00");
    let worked = |when: &str| worked_before(&p, t, at(when)).unwrap();
    assert_eq!(
        [worked("01-05 08:00"), worked("01-06 12:00"), worked("01-07 12:00"), worked("01-08 08:00"), worked("01-20 08:00")],
        [0, 12 * 60, 2 * DAY, 2 * DAY, 5 * DAY]
    );
    assert_eq!(gap_between(&p, t, at("01-06 17:00"), at("01-08 08:00")).unwrap(), DAY);
    // The next moment the task could be worked on: that one, or the next morning, or Monday's.
    let next = |when: &str| next_work(&p, t, at(when)).unwrap();
    assert_eq!(
        [next("01-06 10:00"), next("01-06 17:00"), next("01-09 17:00")],
        [at("01-06 10:00"), at("01-07 08:00"), at("01-12 08:00")]
    );
    assert_eq!(gap_between(&p, t, at("01-09 17:00"), at("01-12 08:00")).unwrap(), 0);
    // The breaks between the parts give the same splits back.
    let pauses = [(at("01-06 17:00"), at("01-08 08:00")), (at("01-08 17:00"), at("01-14 08:00"))];
    assert_eq!(splits_for_pauses(&p, t, t.calc.start, &pauses).unwrap(), t.splits);
    // A weekend is no break, and neither is a pause before the work or after it.
    let none = [
        (at("01-02 08:00"), at("01-05 08:00")),
        (at("01-09 17:00"), at("01-12 08:00")),
        (at("01-20 08:00"), at("01-22 08:00")),
    ];
    let mut plain = t.clone();
    plain.splits.clear();
    assert_eq!(splits_for_pauses(&p, &plain, t.calc.start, &none).unwrap(), []);
}

fn interrupted() -> (Project, Uid) {
    // A long job, and a short urgent one that cannot start before Wednesday, for the same person.
    let mut p = tasks(&[5.0, 2.0]);
    let ana = person(&mut p, "Ana", 0.0);
    assign(&mut p, 1, ana, 1.0);
    assign(&mut p, 2, ana, 1.0);
    constrain(&mut p, 2, ConstraintType::Snet, "01-07 08:00");
    p.tasks[1].priority = 800;
    run(&mut p);
    (p, ana)
}

/// These tests are about stopping a task for a more important one, which is what the order
/// "Priority, Standard" does; in the Standard order the task that begins later waits.
fn urgent_first() -> LevelOptions {
    LevelOptions { order: LevelOrder::PriorityStandard, ..Default::default() }
}

fn apply(p: &mut Project, r: &LevelResult) {
    Command::SetLevelingDelays { delays: r.delays.clone() }.apply(p).unwrap();
    Command::SetSplits { splits: r.splits.clone() }.apply(p).unwrap();
    run(p);
}

#[test]
fn leveling_stops_a_task_under_way_for_a_more_urgent_one() {
    let (mut p, _) = interrupted();
    let r = level(&p, &urgent_first()).unwrap();
    assert!(r.unresolved.is_empty() && r.delays.is_empty());
    assert_eq!(r.splits, [(p.tasks[0].uid, vec![Split { after: 2 * DAY, gap: 2 * DAY, leveled: true }])]);
    apply(&mut p, &r);
    assert_eq!(parts(&p, 1), "01-05 08:00 > 01-06 17:00, 01-09 08:00 > 01-13 17:00");
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-08 17:00");
    assert!(overallocations(&p).unwrap().is_empty());
    // Leveling again starts from scratch and ends in the same place.
    let again = level(&p, &urgent_first()).unwrap();
    assert!(again.splits.is_empty() && again.delays.is_empty());
    // Clearing takes the break away again.
    Command::SetSplits { splits: clear_leveled_splits(&p, None) }.apply(&mut p).unwrap();
    run(&mut p);
    assert_eq!(parts(&p, 1), "01-05 08:00 > 01-09 17:00");
}

#[test]
fn without_splitting_the_whole_task_waits() {
    let (mut p, _) = interrupted();
    let r = level(&p, &LevelOptions { split: false, ..urgent_first() }).unwrap();
    assert!(r.splits.is_empty());
    apply(&mut p, &r);
    assert_eq!(span(&p, 1), "01-09 08:00 > 01-15 17:00");
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-08 17:00");
}

#[test]
fn leveling_keeps_the_splits_a_person_made_and_the_work_that_is_done() {
    let (mut p, _) = interrupted();
    // The person's own break, after the first day.
    split(&mut p, 1, 1.0, 1.0);
    run(&mut p);
    assert_eq!(parts(&p, 1), "01-05 08:00 > 01-05 17:00, 01-07 08:00 > 01-12 17:00");
    let r = level(&p, &urgent_first()).unwrap();
    apply(&mut p, &r);
    // It meets the urgent task right where it goes on, so the whole task has to wait instead.
    assert!(overallocations(&p).unwrap().is_empty());
    assert_eq!(p.tasks[0].splits, [Split::new(DAY, DAY)]);
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-08 17:00");

    // Three days are done: the work that is left may stop, the work that is done may not.
    let (mut p, _) = interrupted();
    p.tasks[0].actual_start = Some(at("01-05 08:00"));
    p.tasks[0].percent_complete = 60.0;
    run(&mut p);
    let r = level(&p, &urgent_first()).unwrap();
    apply(&mut p, &r);
    assert!(p.tasks[0].splits.is_empty());
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-09 17:00");
    assert_eq!(span(&p, 2), "01-12 08:00 > 01-13 17:00");
    // With one day done, the rest stops when the urgent task begins.
    p.tasks[0].percent_complete = 20.0;
    Command::SetLevelingDelays { delays: clear_leveling(&p, None) }.apply(&mut p).unwrap();
    run(&mut p);
    let r = level(&p, &urgent_first()).unwrap();
    apply(&mut p, &r);
    assert_eq!(parts(&p, 1), "01-05 08:00 > 01-06 17:00, 01-09 08:00 > 01-13 17:00");
}

#[test]
fn leveling_within_slack_does_not_split_past_the_end() {
    let (p, _) = interrupted();
    let options = LevelOptions { within_slack: true, ..urgent_first() };
    let r = level(&p, &options).unwrap();
    // Stopping the long task would make the project two days longer.
    assert!(r.splits.is_empty());
    assert!(!r.unresolved.is_empty());
}

/// A task lasts as long as the slowest of its people: the others are done before it ends. With half of the time over, they have
/// done all they have to do.
#[test]
fn everybody_on_a_task_has_a_turn() {
    let mut p = tasks(&[4.0]);
    let who = [("Slow", 4 * DAY), ("Quick", DAY), ("Half", DAY)];
    for (n, (name, work)) in who.into_iter().enumerate() {
        let uid = 50 + n as Uid;
        p.resources.push(Resource::work(uid, name, 10.0));
        p.assignments.push(Assignment { work, ..Assignment::new(90 + uid, p.tasks[0].uid, uid, if n == 2 { 0.5 } else { 1.0 }) });
    }
    p.tasks[0].percent_complete = 50.0;
    run(&mut p);
    let shown: Vec<String> = turns(&p)
        .unwrap()
        .iter()
        .map(|t| format!("{} > {}, {} days, {}", t.start.format("%m-%d %H:%M"), t.finish.format("%m-%d %H:%M"), t.minutes / DAY, t.spent))
        .collect();
    // On screen too: 16 of 32 hours of the first, and 8 of 8 of both others.
    let c = &p.tasks[0].calc;
    assert_eq!((c.work, c.actual_work, c.actual_cost), (6 * DAY, 4 * DAY, 320.0));
    // Without the first, nobody works until the end of these four days, so nothing says who has done what: half each.
    let mut q = p.clone();
    q.assignments.remove(0);
    run(&mut q);
    assert_eq!((q.tasks[0].calc.work, q.tasks[0].calc.actual_work), (2 * DAY, DAY));
    assert_eq!(
        shown,
        ["01-05 08:00 > 01-08 17:00, 4 days, 160", "01-05 08:00 > 01-05 17:00, 1 days, 80", "01-05 08:00 > 01-06 17:00, 2 days, 80"]
    );
}

/// One task of so many days with these people on it: work, units and rate of 10 an hour, 20 for overtime.
fn crew(days: f64, who: &[(i64, f64)]) -> Project {
    let mut p = tasks(&[days]);
    for (n, (work, units)) in who.iter().enumerate() {
        let uid = 50 + n as Uid;
        let mut r = Resource::work(uid, &format!("Person {n}"), 10.0);
        r.rate_tables[0][0].overtime = 20.0;
        p.resources.push(r);
        p.assignments.push(Assignment { work: *work, ..Assignment::new(90 + uid, p.tasks[0].uid, uid, *units) });
    }
    p
}
/// `"01-05 08:00 > 01-06 17:00, …"` of an assignment.
fn turn(p: &Project, a: usize) -> String {
    let shown = |x: &Part| format!("{} > {}", x.start.format("%m-%d %H:%M"), x.finish.format("%m-%d %H:%M"));
    turns(p).unwrap()[a].parts.iter().map(shown).collect::<Vec<_>>().join(", ")
}

#[test]
fn a_typed_delay_lets_somebody_begin_later() {
    let mut p = crew(2.0, &[(2 * DAY, 1.0), (2 * DAY, 1.0)]);
    p.assignments[1].delay = DAY;
    run(&mut p);
    assert_eq!((turn(&p, 0).as_str(), turn(&p, 1).as_str()), ("01-05 08:00 > 01-06 17:00", "01-06 08:00 > 01-07 17:00"));
    assert_eq!((span(&p, 1).as_str(), p.tasks[0].calc.duration), ("01-05 08:00 > 01-07 17:00", 3 * DAY));
    // On top of what leveling makes them wait, and clearing the leveling leaves it.
    p.assignments[1].leveling_delay = DAY;
    run(&mut p);
    assert_eq!(turn(&p, 1), "01-07 08:00 > 01-08 17:00");
    assert_eq!(p.assignments[1].wait(), 2 * DAY);
}

#[test]
fn people_work_their_own_time_around_a_break() {
    // Four days with a day off after the second. The second person has three days of work, the third one day.
    let mut p = crew(4.0, &[(4 * DAY, 1.0), (3 * DAY, 1.0), (DAY, 1.0)]);
    split(&mut p, 1, 2.0, 1.0);
    run(&mut p);
    assert_eq!(turn(&p, 0), "01-05 08:00 > 01-06 17:00, 01-08 08:00 > 01-09 17:00");
    assert_eq!(turn(&p, 1), "01-05 08:00 > 01-06 17:00, 01-08 08:00 > 01-08 17:00");
    assert_eq!(turn(&p, 2), "01-05 08:00 > 01-05 17:00");
    let all = turns(&p).unwrap();
    assert_eq!(all[1].stretches, [(0, 2 * DAY), (3 * DAY, 4 * DAY)]);
    // The task is worked on in two stretches, and in its own time the break counts.
    let task: Vec<_> = busy(&p).unwrap()[0].iter().map(|b| (b.from, b.to)).collect();
    assert_eq!(task, [(0, 2 * DAY), (3 * DAY, 5 * DAY)]);
}

#[test]
fn work_done_up_to_a_break_goes_on_when_work_does() {
    let mut p = crew(4.0, &[(4 * DAY, 1.0)]);
    split(&mut p, 1, 2.0, 1.0);
    p.tasks[0].percent_complete = 50.0;
    run(&mut p);
    let far = progress(&p).unwrap()[0].unwrap();
    // The break is part of what is left.
    assert_eq!((far.stop, far.resume), (at("01-06 17:00"), at("01-07 08:00")));
    assert_eq!(turns(&p).unwrap()[0].done, 2.0 * DAY as f64);
}

#[test]
fn overtime_is_worked_and_paid_along_with_the_time() {
    // Six days of work of which one is overtime: five days long, 400 + 160.
    let mut p = crew(5.0, &[(6 * DAY, 1.0)]);
    p.assignments[0].overtime_work = DAY;
    p.tasks[0].percent_complete = 40.0;
    run(&mut p);
    let c = &p.tasks[0].calc;
    assert_eq!((c.cost, c.actual_cost, c.actual_work), (560.0, 224.0, 1152));
    // A contour shapes the regular work only: 40 % of the overtime, and less than that of the rest.
    let mut p = crew(10.0, &[(6 * DAY, 1.0)]);
    (p.assignments[0].overtime_work, p.assignments[0].contour) = (DAY, Contour::Bell);
    p.tasks[0].percent_complete = 40.0;
    run(&mut p);
    let regular = Contour::Bell.done(40.0);
    assert!(regular < 0.4);
    let c = &p.tasks[0].calc;
    assert_eq!(c.actual_work, (5.0 * DAY as f64 * regular + 0.4 * DAY as f64).round() as i64);
    assert!((c.actual_cost - (400.0 * regular + 160.0 * 0.4)).abs() < 0.01, "{}", c.actual_cost);
    assert_eq!(turns(&p).unwrap()[0].overtime, [160.0, 64.0]);
}

/// A damaged file can give somebody hardly any units: their work would take longer than there is time.
#[test]
fn somebody_with_hardly_any_units_does_not_work_for_ever() {
    let mut p = crew(2.0, &[(2 * DAY, 1.0), (2 * DAY, 7.3e-222)]);
    p.assignments[1].delay = DAY;
    run(&mut p);
    assert_eq!((span(&p, 1).as_str(), p.tasks[0].calc.duration), ("01-05 08:00 > 01-07 17:00", 3 * DAY));
    assert_eq!(turns(&p).unwrap().len() + busy(&p).unwrap().len(), 3);
}
