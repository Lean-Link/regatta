//! Summaries, resources, cost, leveling and earned value.
mod common;
use common::*;
use core_model::*;
use scheduler::*;

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}

#[test]
fn summaries_span_their_subtasks() {
    let mut p = tasks(&[1.0, 2.0, 3.0, 1.0]);
    levels(&mut p, &[1, 2, 2, 1]);
    fs(&mut p, 2, 3);
    run(&mut p);
    let c = &p.tasks[0].calc;
    assert!(c.summary && c.critical);
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-09 17:00");
    assert_eq!(c.duration, 5 * DAY);
}

#[test]
fn nested_summaries_roll_up() {
    let mut p = tasks(&[0.0, 0.0, 2.0, 0.0, 3.0]);
    levels(&mut p, &[1, 2, 3, 2, 3]);
    fs(&mut p, 3, 5);
    run(&mut p);
    assert_eq!(span(&p, 2), "01-05 08:00 > 01-06 17:00");
    assert_eq!(span(&p, 4), "01-07 08:00 > 01-09 17:00");
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-09 17:00");
}

#[test]
fn percent_complete_is_weighted_by_duration() {
    let mut p = tasks(&[0.0, 1.0, 3.0]);
    levels(&mut p, &[1, 2, 2]);
    p.tasks[1].percent_complete = 100.0;
    run(&mut p);
    close(p.tasks[0].calc.percent_complete, 25.0);
}

#[test]
fn a_phase_shows_a_whole_percent_and_spends_its_fixed_cost_by_it() {
    // 3 of 16 days done is 18.75%: shown as 19%, and 19% of the fixed cost counts as spent.
    let mut p = tasks(&[0.0, 3.0, 13.0]);
    levels(&mut p, &[1, 2, 2]);
    fs(&mut p, 2, 3);
    p.tasks[0].fixed_cost = 500.0;
    p.tasks[1].percent_complete = 100.0;
    run(&mut p);
    let phase = &p.tasks[0].calc;
    close(phase.percent_complete, 19.0);
    close(phase.actual_cost, 95.0);
    assert_eq!(phase.actual_duration, 3 * DAY);
}

#[test]
fn a_phase_reaches_100_percent_only_when_every_task_is_finished() {
    let mut p = tasks(&[0.0, 1.0, 1.0, 0.0]);
    levels(&mut p, &[1, 2, 2, 2]);
    p.tasks[1].percent_complete = 100.0;
    p.tasks[2].percent_complete = 99.0;
    run(&mut p);
    close(p.tasks[0].calc.percent_complete, 99.0);
    p.tasks[2].percent_complete = 100.0;
    run(&mut p);
    // The milestone at the end is still open.
    close(p.tasks[0].calc.percent_complete, 99.0);
    p.tasks[3].percent_complete = 100.0;
    run(&mut p);
    close(p.tasks[0].calc.percent_complete, 100.0);
}

#[test]
fn links_from_and_to_summaries() {
    let mut p = tasks(&[0.0, 2.0, 4.0, 0.0, 1.0, 1.0]);
    levels(&mut p, &[1, 2, 2, 1, 2, 2]);
    fs(&mut p, 1, 4);
    run(&mut p);
    assert_eq!(span(&p, 5), "01-09 08:00 > 01-09 17:00");
    assert_eq!(span(&p, 6), "01-09 08:00 > 01-09 17:00");
    assert_eq!(slack(&p, 2).0, 2 * DAY);
    assert_eq!(slack(&p, 3).0, 0);
}

#[test]
fn a_summary_constraint_holds_its_subtasks() {
    let mut p = tasks(&[0.0, 1.0]);
    levels(&mut p, &[1, 2]);
    constrain(&mut p, 1, ConstraintType::Snet, "01-14 08:00");
    run(&mut p);
    assert_eq!(span(&p, 2), "01-14 08:00 > 01-14 17:00");
}

#[test]
fn an_inactive_summary_silences_its_subtasks() {
    let mut p = tasks(&[0.0, 9.0, 1.0]);
    levels(&mut p, &[1, 2, 1]);
    fs(&mut p, 2, 3);
    p.tasks[0].active = false;
    run(&mut p);
    assert_eq!(span(&p, 3), "01-05 08:00 > 01-05 17:00");
}

#[test]
fn work_and_cost_roll_up() {
    let mut p = tasks(&[0.0, 1.0, 2.0]);
    levels(&mut p, &[1, 2, 2]);
    let ana = person(&mut p, "Ana", 50.0);
    assign(&mut p, 2, ana, 1.0);
    assign(&mut p, 3, ana, 0.5);
    p.tasks[1].fixed_cost = 100.0;
    p.tasks[0].fixed_cost = 7.0;
    run(&mut p);
    close(p.tasks[1].calc.cost, 8.0 * 50.0 + 100.0);
    assert_eq!(p.tasks[0].calc.work, 960);
    close(p.tasks[0].calc.cost, 16.0 * 50.0 + 107.0);
}

#[test]
fn material_cost_and_per_use() {
    let mut p = tasks(&[1.0]);
    let uid = p.alloc_uid();
    let mut paint = Resource::new(uid, "Paint", ResourceKind::Material);
    paint.rate_tables[0][0] = CostRate { standard: 12.0, per_use: 5.0, ..Default::default() };
    p.resources.push(paint);
    assign(&mut p, 1, uid, 3.0);
    let fee = p.alloc_uid();
    p.resources.push(Resource::new(fee, "Fee", ResourceKind::Cost));
    assign(&mut p, 1, fee, 1.0);
    p.assignments[1].cost_amount = 250.0;
    run(&mut p);
    close(p.tasks[0].calc.cost, 41.0 + 250.0);
    assert_eq!(p.tasks[0].calc.work, 0);
}

#[test]
fn a_per_use_charge_is_spent_when_work_begins() {
    for (percent, want) in [(0.0, 0.0), (25.0, 5.0 + 9.0), (100.0, 41.0)] {
        let mut p = tasks(&[1.0]);
        let uid = p.alloc_uid();
        let mut paint = Resource::new(uid, "Paint", ResourceKind::Material);
        paint.rate_tables[0][0] = CostRate { standard: 12.0, per_use: 5.0, ..Default::default() };
        p.resources.push(paint);
        assign(&mut p, 1, uid, 3.0);
        p.tasks[0].percent_complete = percent;
        run(&mut p);
        close(p.tasks[0].calc.actual_cost, want);
        close(p.tasks[0].calc.remaining_cost, 41.0 - want);
    }
}

#[test]
fn a_rate_change_applies_from_its_date() {
    // Microsoft Project writes the start of the working day.
    for from in ["01-07 00:00", "01-07 08:00"] {
        let mut p = tasks(&[4.0]);
        let ana = person(&mut p, "Ana", 10.0);
        let row = CostRate { from: Some(at(from)), standard: 20.0, ..Default::default() };
        p.resources[0].rate_tables[0].push(row);
        assign(&mut p, 1, ana, 1.0);
        run(&mut p);
        close(p.tasks[0].calc.cost, 16.0 * 10.0 + 16.0 * 20.0);
    }
}

/// Microsoft Project lets people work on a summary task itself. They do so for as long as it lasts, on top of what is under it.
#[test]
fn people_on_a_summary_work_for_as_long_as_it_lasts() {
    let mut p = tasks(&[0.0, 0.0, 3.0, 2.0]);
    levels(&mut p, &[1, 2, 3, 3]);
    fs(&mut p, 3, 4);
    let ana = person(&mut p, "Ana", 50.0);
    let ben = person(&mut p, "Ben", 20.0);
    assign(&mut p, 2, ana, 0.5);
    assign(&mut p, 3, ben, 1.0);
    p.tasks[1].fixed_cost = 7.0;
    p.tasks[2].percent_complete = 100.0;
    run(&mut p);
    let c = |p: &Project, i: usize| p.tasks[i].calc.clone();
    assert_eq!((c(&p, 1).duration, c(&p, 1).percent_complete), (5 * 480, 60.0));
    for i in [0, 1] {
        assert_eq!((c(&p, i).work, c(&p, i).actual_work), ((20 + 24) * 60, (12 + 24) * 60));
        close(c(&p, i).cost, 20.0 * 50.0 + 24.0 * 20.0 + 7.0);
        close(c(&p, i).actual_cost, 0.6 * (20.0 * 50.0 + 7.0) + 24.0 * 20.0);
    }
    let days = daily_work(&p).unwrap();
    close(days.iter().map(|d| d.minutes).sum(), 44.0 * 60.0);
    close(days.iter().filter(|d| d.resource == ana).map(|d| d.actual_minutes).sum(), 12.0 * 60.0);
    // A longer task under it is more work for the one on the summary.
    p.tasks[3].duration = Duration::days(4);
    run(&mut p);
    assert_eq!(p.assignments[0].work, 7 * 240);
    // Off with the summary, they do nothing.
    p.tasks[0].active = false;
    run(&mut p);
    assert!(daily_work(&p).unwrap().is_empty());
}

#[test]
fn accrual_decides_actual_cost() {
    for (how, percent, want) in [
        (resource::Accrual::Start, 10.0, 80.0),
        (resource::Accrual::Prorated, 10.0, 8.0),
        (resource::Accrual::End, 99.0, 0.0),
        (resource::Accrual::End, 100.0, 80.0),
    ] {
        let mut p = tasks(&[1.0]);
        let ana = person(&mut p, "Ana", 10.0);
        p.resources[0].accrue_at = how;
        assign(&mut p, 1, ana, 1.0);
        p.tasks[0].percent_complete = percent;
        run(&mut p);
        close(p.tasks[0].calc.actual_cost, want);
    }
}

#[test]
fn a_persons_days_off_stretch_the_task() {
    let mut p = tasks(&[3.0]);
    let cal = p.alloc_uid();
    let mut own = Calendar::derived(cal, "Ana", 1);
    own.exceptions.push(CalendarException::holiday("Leave", date("01-06"), date("01-06")));
    p.calendars.push(own);
    let ana = person(&mut p, "Ana", 0.0);
    p.resources[0].calendar_uid = Some(cal);
    assign(&mut p, 1, ana, 1.0);
    run(&mut p);
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-08 17:00");
}

#[test]
fn a_task_calendar_can_ignore_resource_calendars() {
    let mut p = tasks(&[3.0]);
    let ana = person(&mut p, "Ana", 0.0);
    p.resources[0].calendar_uid = Some(1);
    assign(&mut p, 1, ana, 1.0);
    p.tasks[0].calendar_uid = Some(2);
    run(&mut p);
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-07 17:00");
    p.tasks[0].ignore_resource_calendar = true;
    run(&mut p);
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-06 08:00");
}

#[test]
fn daily_work_adds_up_to_the_assignment() {
    let mut p = tasks(&[2.5]);
    let ana = person(&mut p, "Ana", 10.0);
    assign(&mut p, 1, ana, 0.5);
    p.tasks[0].percent_complete = 40.0;
    run(&mut p);
    let days = daily_work(&p).unwrap();
    let minutes: Vec<f64> = days.iter().map(|d| d.minutes).collect();
    assert_eq!(minutes, [240.0, 240.0, 120.0]);
    close(days.iter().map(|d| d.actual_minutes).sum(), 240.0);
    close(days.iter().map(|d| d.cost).sum(), 100.0);
}

/// Two parallel two-day tasks for one person.
fn clash() -> (Project, Uid) {
    let mut p = tasks(&[2.0, 2.0]);
    let ana = person(&mut p, "Ana", 0.0);
    assign(&mut p, 1, ana, 1.0);
    assign(&mut p, 2, ana, 1.0);
    run(&mut p);
    (p, ana)
}

fn apply(p: &mut Project, r: &LevelResult) {
    Command::SetLevelingDelays { delays: r.delays.clone() }.apply(p).unwrap();
    Command::SetAssignmentDelays { delays: r.assignment_delays.clone() }.apply(p).unwrap();
    run(p);
}

/// The days on which the person works on the task of this row, as `05 06`.
fn days_of(p: &Project, row: usize, who: Uid) -> String {
    let task = p.tasks[row - 1].uid;
    let days: Vec<String> = daily_work(p)
        .unwrap()
        .iter()
        .filter(|d| d.task == task && d.resource == who && d.minutes > 0.0)
        .map(|d| d.date.format("%d").to_string())
        .collect();
    days.join(" ")
}

#[test]
fn leveling_makes_only_the_person_with_too_much_work_wait() {
    let (mut p, ana) = clash();
    let ben = person(&mut p, "Ben", 10.0);
    assign(&mut p, 2, ben, 1.0);
    run(&mut p);
    let r = level(&p, &LevelOptions::default()).unwrap();
    assert!(r.unresolved.is_empty() && r.delays.is_empty());
    assert_eq!(r.assignment_delays.len(), 1);
    apply(&mut p, &r);
    // Ben begins with the task; Ana joins when her other task is done, and the task lasts
    // until she is.
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-06 17:00");
    assert_eq!(span(&p, 2), "01-05 08:00 > 01-08 17:00");
    assert_eq!(p.tasks[1].calc.duration, 4 * DAY);
    assert_eq!(p.tasks[1].duration.minutes, 2 * DAY);
    assert_eq!(days_of(&p, 2, ben), "05 06");
    assert_eq!(days_of(&p, 2, ana), "07 08");
    assert!(overallocations(&p).unwrap().is_empty());
    // Nobody works more for it, so the cost is what it was.
    close(p.tasks[1].calc.cost, 2.0 * 8.0 * 10.0);
    // A task after it waits for the one who is done last.
    let uid = p.alloc_uid();
    p.tasks.push(Task::new(uid, "After", Duration::days(1)));
    fs(&mut p, 2, 3);
    run(&mut p);
    assert_eq!(span(&p, 3), "01-09 08:00 > 01-09 17:00");
    assert_eq!(slack(&p, 2), (0, 0));
    p.tasks.pop();

    // Clearing lets everybody begin together again.
    Command::SetAssignmentDelays { delays: clear_assignment_delays(&p, None) }.apply(&mut p).unwrap();
    run(&mut p);
    assert_eq!(span(&p, 2), "01-05 08:00 > 01-06 17:00");
    assert_eq!(days_of(&p, 2, ana), "05 06");

    // Without the option tasks wait as a whole, and the one with two people goes first, as
    // in Microsoft Project (decision 184): Ana's own task waits for it.
    let whole = LevelOptions { assignments: false, ..Default::default() };
    let r = level(&p, &whole).unwrap();
    assert!(r.assignment_delays.is_empty());
    apply(&mut p, &r);
    assert_eq!(span(&p, 1), "01-07 08:00 > 01-08 17:00");
    assert_eq!(span(&p, 2), "01-05 08:00 > 01-06 17:00");
    assert_eq!(days_of(&p, 2, ben), "05 06");
}

#[test]
fn a_task_scheduled_by_hand_gives_way_only_when_no_other_task_can() {
    // Seen in Microsoft Project on 2026-12-23: next to a task that sets its own dates, the one
    // scheduled by hand stays, wherever it is in the list.
    let (mut p, _) = clash();
    p.tasks[1].mode = TaskMode::Manual;
    p.tasks[1].manual_start = Some(at("01-05 08:00"));
    p.tasks[1].manual_finish = Some(at("01-06 17:00"));
    run(&mut p);
    let r = level(&p, &LevelOptions::default()).unwrap();
    assert!(r.unresolved.is_empty());
    let mut q = p.clone();
    apply(&mut q, &r);
    assert_eq!(span(&q, 1), "01-07 08:00 > 01-08 17:00");
    assert_eq!(span(&q, 2), "01-05 08:00 > 01-06 17:00");

    // Two tasks by hand: the second waits, as long as it was, and keeps the start it was given.
    p.tasks[0].mode = TaskMode::Manual;
    p.tasks[0].manual_start = Some(at("01-05 08:00"));
    run(&mut p);
    let r = level(&p, &LevelOptions::default()).unwrap();
    assert!(r.unresolved.is_empty());
    let mut q = p.clone();
    apply(&mut q, &r);
    assert_eq!(span(&q, 1), "01-05 08:00 > 01-06 17:00");
    assert_eq!(span(&q, 2), "01-07 08:00 > 01-08 17:00");
    assert_eq!(q.tasks[1].manual_start, Some(at("01-05 08:00")));
    Command::SetLevelingDelays { delays: clear_leveling(&q, None) }.apply(&mut q).unwrap();
    run(&mut q);
    assert_eq!(span(&q, 2), "01-05 08:00 > 01-06 17:00");

    // With the option off neither may move, and the clash stays.
    let fixed = LevelOptions { manual: false, ..Default::default() };
    let r = level(&p, &fixed).unwrap();
    assert!(r.delays.is_empty() && !r.unresolved.is_empty());
}

/// Five tasks that all begin on Monday, leveled in Microsoft Project on 2026-12-23 (Standard
/// order): the dates, each person's days and the durations below are the ones it gave.
#[test]
fn single_people_wait_as_in_microsoft_project() {
    let mut p = tasks(&[2.0, 3.0, 2.0, 1.0, 4.0]);
    let (ana, ben, cy) = (person(&mut p, "Ana", 0.0), person(&mut p, "Ben", 0.0), person(&mut p, "Cy", 0.0));
    for (row, who) in [(1, ana), (2, ana), (2, ben), (3, ben), (4, ana), (4, ben), (4, cy), (5, cy)] {
        assign(&mut p, row, who, 1.0);
    }
    run(&mut p);
    let options = LevelOptions { order: LevelOrder::Standard, ..Default::default() };
    let r = level(&p, &options).unwrap();
    assert!(r.unresolved.is_empty());
    Command::SetSplits { splits: r.splits.clone() }.apply(&mut p).unwrap();
    apply(&mut p, &r);
    let spans: Vec<String> = (1..=5).map(|row| span(&p, row)).collect();
    assert_eq!(
        spans,
        [
            "01-08 08:00 > 01-09 17:00",
            "01-05 08:00 > 01-07 17:00",
            "01-08 08:00 > 01-09 17:00",
            "01-09 08:00 > 01-12 17:00",
            "01-05 08:00 > 01-08 17:00",
        ]
    );
    // On the fourth task Cy begins on Friday; Ana and Ben each wait one working day more, over
    // the weekend. Everybody waits, so the task itself begins with the first of them.
    assert_eq!(days_of(&p, 4, cy), "09");
    assert_eq!(days_of(&p, 4, ana), "12");
    assert_eq!(days_of(&p, 4, ben), "12");
    let waits: Vec<i64> = p.assignments.iter().filter(|a| a.task_uid == p.tasks[3].uid).map(|a| a.leveling_delay).collect();
    assert_eq!(waits, [DAY, DAY, 0]);
    assert!(p.tasks[3].leveling_delay > 0);
    // Its duration is the time somebody works on it: Friday and Monday.
    assert_eq!(p.tasks[3].calc.duration, 2 * DAY);
    assert!(overallocations(&p).unwrap().is_empty());
}

/// From the same comparison: a person at half time who waits four working days, and a task
/// whose duration leaves out the days between its people's turns.
#[test]
fn the_duration_of_a_staggered_task_leaves_out_the_days_nobody_works() {
    let mut p = tasks(&[4.0, 2.0, 4.0, 3.0, 2.0]);
    let (ana, ben, cy) = (person(&mut p, "Ana", 0.0), person(&mut p, "Ben", 0.0), person(&mut p, "Cy", 0.0));
    for (row, who, units) in [(1, ana, 1.0), (2, ana, 0.5), (2, ben, 1.0), (3, ana, 0.5), (4, ben, 1.0), (4, cy, 1.0), (5, cy, 1.0)] {
        assign(&mut p, row, who, units);
    }
    fs(&mut p, 1, 4);
    run(&mut p);
    let options = LevelOptions { order: LevelOrder::Standard, ..Default::default() };
    let r = level(&p, &options).unwrap();
    assert!(r.unresolved.is_empty());
    apply(&mut p, &r);
    let spans: Vec<String> = (1..=5).map(|row| span(&p, row)).collect();
    assert_eq!(
        spans,
        [
            "01-05 08:00 > 01-08 17:00",
            "01-05 08:00 > 01-12 17:00",
            "01-09 08:00 > 01-14 17:00",
            "01-09 08:00 > 01-13 17:00",
            "01-05 08:00 > 01-06 17:00",
        ]
    );
    assert_eq!(days_of(&p, 2, ben), "05 06");
    assert_eq!(days_of(&p, 2, ana), "09 12");
    let wait = p.assignments.iter().find(|a| a.task_uid == p.tasks[1].uid && a.resource_uid == ana).unwrap().leveling_delay;
    assert_eq!(wait, 4 * DAY);
    assert_eq!(p.tasks[1].calc.duration, 4 * DAY);
}

#[test]
fn leveling_can_be_cleared_for_some_tasks_only() {
    let mut p = tasks(&[1.0, 1.0, 1.0]);
    let ana = person(&mut p, "Ana", 0.0);
    for row in 1..=3 {
        assign(&mut p, row, ana, 1.0);
    }
    run(&mut p);
    let r = level(&p, &LevelOptions::default()).unwrap();
    apply(&mut p, &r);
    assert_eq!(span(&p, 2), "01-06 08:00 > 01-06 17:00");
    assert_eq!(span(&p, 3), "01-07 08:00 > 01-07 17:00");
    let last = [p.tasks[2].uid];
    assert_eq!(clear_leveling(&p, Some(&last)).len(), 1);
    Command::SetLevelingDelays { delays: clear_leveling(&p, Some(&last)) }.apply(&mut p).unwrap();
    run(&mut p);
    assert_eq!(span(&p, 2), "01-06 08:00 > 01-06 17:00");
    assert_eq!(span(&p, 3), "01-05 08:00 > 01-05 17:00");
}

#[test]
fn overallocation_is_found_with_its_tasks() {
    let (p, ana) = clash();
    let over = overallocations(&p).unwrap();
    assert_eq!((over[0].resource, over[0].start, over[0].units), (ana, at("01-05 08:00"), 2.0));
    assert_eq!(over[0].tasks.len(), 2);
    assert!(p.tasks.iter().all(|t| t.calc.overallocated));
}

#[test]
fn half_time_twice_is_fine() {
    let mut p = tasks(&[2.0, 2.0]);
    let ana = person(&mut p, "Ana", 0.0);
    assign(&mut p, 1, ana, 0.5);
    assign(&mut p, 2, ana, 0.5);
    run(&mut p);
    assert!(overallocations(&p).unwrap().is_empty());
}

#[test]
fn touching_tasks_do_not_overlap() {
    let (mut p, _) = clash();
    fs(&mut p, 1, 2);
    run(&mut p);
    assert!(overallocations(&p).unwrap().is_empty());
}

#[test]
fn leveling_removes_the_overlap_and_clears() {
    let (mut p, _) = clash();
    let r = level(&p, &LevelOptions::default()).unwrap();
    assert!(r.unresolved.is_empty());
    apply(&mut p, &r);
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-06 17:00");
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-08 17:00");
    Command::SetLevelingDelays { delays: clear_leveling(&p, None) }.apply(&mut p).unwrap();
    run(&mut p);
    assert_eq!(span(&p, 2), "01-05 08:00 > 01-06 17:00");
}

#[test]
fn leveling_moves_the_lower_priority() {
    let (mut p, _) = clash();
    p.tasks[1].priority = 900;
    let r = level(&p, &LevelOptions::default()).unwrap();
    apply(&mut p, &r);
    assert_eq!(span(&p, 1), "01-07 08:00 > 01-08 17:00");
    assert_eq!(span(&p, 2), "01-05 08:00 > 01-06 17:00");
}

#[test]
fn id_only_leveling_ignores_priority() {
    let (mut p, _) = clash();
    p.tasks[1].priority = 900;
    let options = LevelOptions { order: LevelOrder::IdOnly, ..Default::default() };
    let r = level(&p, &options).unwrap();
    apply(&mut p, &r);
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-08 17:00");
}

#[test]
fn priority_1000_is_never_moved() {
    let (mut p, _) = clash();
    for t in &mut p.tasks {
        t.priority = 1000;
    }
    let r = level(&p, &LevelOptions::default()).unwrap();
    assert!(r.delays.is_empty() && !r.unresolved.is_empty());
}

#[test]
fn leveling_within_slack_keeps_the_end_date() {
    let (mut p, _) = clash();
    let options = LevelOptions { within_slack: true, ..Default::default() };
    assert!(level(&p, &options).unwrap().delays.is_empty());
    let uid = p.alloc_uid();
    p.tasks.push(Task::new(uid, "Long", Duration::days(10)));
    run(&mut p);
    let r = level(&p, &options).unwrap();
    assert!(r.unresolved.is_empty() && r.delays.len() == 1);
}

#[test]
fn leveling_respects_successors() {
    let mut p = tasks(&[2.0, 2.0, 1.0]);
    let ana = person(&mut p, "Ana", 0.0);
    for row in 1..=3 {
        assign(&mut p, row, ana, 1.0);
    }
    fs(&mut p, 2, 3);
    run(&mut p);
    let r = level(&p, &LevelOptions::default()).unwrap();
    apply(&mut p, &r);
    assert!(overallocations(&p).unwrap().is_empty());
    assert!(p.tasks[2].calc.start >= p.tasks[1].calc.finish);
}

#[test]
fn someone_overbooked_by_one_task_is_reported() {
    let mut p = tasks(&[2.0]);
    let ana = person(&mut p, "Ana", 0.0);
    assign(&mut p, 1, ana, 2.0);
    run(&mut p);
    let r = level(&p, &LevelOptions::default()).unwrap();
    assert_eq!((r.delays.len(), r.unresolved.len()), (0, 2 * 2));
}

/// One four-day task at 10/h, baselined, half done after three days with status Wed evening.
fn evm() -> (Project, NaiveDateTime) {
    let mut p = tasks(&[4.0]);
    let ana = person(&mut p, "Ana", 10.0);
    assign(&mut p, 1, ana, 1.0);
    run(&mut p);
    Command::SetBaseline { number: 0, uids: None }.apply(&mut p).unwrap();
    p.tasks[0].percent_complete = 50.0;
    run(&mut p);
    (p, at("01-07 17:00"))
}

#[test]
fn earned_value_behind_schedule() {
    let (p, status) = evm();
    let e = earned_value(&p, status).unwrap()[0];
    close(e.bac, 320.0);
    close(e.pv, 240.0);
    close(e.ev, 160.0);
    close(e.ac, 160.0);
    close(e.sv, -80.0);
    close(e.cv, 0.0);
    close(e.spi, 2.0 / 3.0);
    close(e.cpi, 1.0);
    close(e.eac, 320.0);
    close(e.vac, 0.0);
}

#[test]
fn earned_value_over_budget() {
    let (mut p, status) = evm();
    p.resources[0].rate_tables[0][0].standard = 20.0;
    run(&mut p);
    let e = earned_value(&p, status).unwrap()[0];
    close(e.ac, 320.0);
    close(e.cv, -160.0);
    close(e.cpi, 0.5);
    close(e.eac, 640.0);
    close(e.vac, -320.0);
}

#[test]
fn earned_value_without_a_baseline_is_zero() {
    let mut p = tasks(&[1.0]);
    run(&mut p);
    let e = earned_value(&p, at("01-09 17:00")).unwrap()[0];
    assert_eq!((e.bac, e.pv, e.ev, e.spi, e.cpi), (0.0, 0.0, 0.0, 0.0, 0.0));
}

#[test]
fn physical_percent_replaces_percent_complete() {
    let (mut p, status) = evm();
    p.tasks[0].physical_percent = Some(75.0);
    close(earned_value(&p, status).unwrap()[0].ev, 240.0);
}

#[test]
fn earned_value_sums_into_summaries() {
    let mut p = tasks(&[0.0, 1.0, 1.0]);
    levels(&mut p, &[1, 2, 2]);
    let ana = person(&mut p, "Ana", 10.0);
    assign(&mut p, 2, ana, 1.0);
    assign(&mut p, 3, ana, 0.5);
    run(&mut p);
    Command::SetBaseline { number: 0, uids: None }.apply(&mut p).unwrap();
    let e = earned_value(&p, at("01-05 17:00")).unwrap();
    close(e[0].bac, 120.0);
    close(e[0].pv, 120.0);
}

#[test]
fn the_s_curve_climbs_to_the_budget_and_stops_at_status() {
    let (p, status) = evm();
    let c = s_curve(&p, status, 20).unwrap();
    assert!(c.windows(2).all(|w| w[1].pv >= w[0].pv));
    close(c.last().unwrap().pv, 320.0);
    assert!(c[0].ev.is_some() && c.last().unwrap().ev.is_none());
    close(c.iter().filter_map(|x| x.ev).next_back().unwrap(), 160.0);
}

#[test]
fn variance_is_measured_from_baseline_0() {
    let (mut p, _) = evm();
    p.tasks[0].duration = Duration::days(6);
    run(&mut p);
    let c = &p.tasks[0].calc;
    assert_eq!((c.start_variance, c.finish_variance, c.duration_variance), (0, 2 * DAY, 2 * DAY));
}

/// Compared with Microsoft Project, 2026-12-22.
#[test]
fn slack_of_started_tasks_and_phases() {
    // Phase A holds B then C; D is ten days long and sets the end.
    let mut p = tasks(&[0.0, 2.0, 2.0, 10.0]);
    levels(&mut p, &[1, 2, 2, 1]);
    fs(&mut p, 2, 3);
    run(&mut p);
    let phase = &p.tasks[0].calc;
    assert_eq!((phase.total_slack, phase.free_slack), (6 * DAY, 6 * DAY));
    assert_eq!(phase.late_start, at("01-13 08:00"));

    // Once B has begun it cannot begin later, but it can still finish later.
    p.tasks[1].percent_complete = 50.0;
    run(&mut p);
    let (phase, b) = (&p.tasks[0].calc, &p.tasks[1].calc);
    assert_eq!((b.late_start, phase.late_start), (b.start, b.start));
    assert_eq!(b.total_slack, 6 * DAY);
}

/// A phase whose own dates have room is not critical, even around a task that has none.
#[test]
fn a_phase_is_judged_by_its_own_dates() {
    // Phase A holds B (free to slip) and C (fixed date, no room); D sets the end.
    let mut p = tasks(&[0.0, 1.0, 1.0, 10.0]);
    levels(&mut p, &[1, 2, 2, 1]);
    constrain(&mut p, 3, ConstraintType::Mso, "01-07 08:00");
    run(&mut p);
    let (phase, fixed) = (&p.tasks[0].calc, &p.tasks[2].calc);
    assert!(fixed.critical && fixed.total_slack == 0);
    assert_eq!(phase.total_slack, 2 * DAY);
    assert!(!phase.critical);
}

/// Ana has tasks 1 and 2 at once, Ben tasks 3 and 4.
fn two_clashes() -> (Project, Uid, Uid) {
    let mut p = tasks(&[2.0, 2.0, 2.0, 2.0]);
    let (ana, ben) = (person(&mut p, "Ana", 0.0), person(&mut p, "Ben", 0.0));
    assign(&mut p, 1, ana, 1.0);
    assign(&mut p, 2, ana, 1.0);
    assign(&mut p, 3, ben, 1.0);
    assign(&mut p, 4, ben, 1.0);
    run(&mut p);
    (p, ana, ben)
}

#[test]
fn leveling_one_person_leaves_the_others_as_they_are() {
    let (mut p, ana, ben) = two_clashes();
    let options = LevelOptions { resources: Some(vec![ana]), ..Default::default() };
    let r = level(&p, &options).unwrap();
    // Nothing of Ana's is left over; what Ben has too much of is not hers to report.
    assert!(r.unresolved.is_empty());
    apply(&mut p, &r);
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-08 17:00");
    assert_eq!(span(&p, 3), span(&p, 4));
    let left = overallocations(&p).unwrap();
    assert!(!left.is_empty() && left.iter().all(|o| o.resource == ben));
}

#[test]
fn leveling_a_part_forgets_only_the_earlier_leveling_of_that_part() {
    let (mut p, ana, _) = two_clashes();
    let all = level(&p, &LevelOptions::default()).unwrap();
    apply(&mut p, &all);
    assert_eq!(span(&p, 4), "01-07 08:00 > 01-08 17:00");
    // Ana's tasks come out as they are, and the delay of Ben's task is not taken back.
    let options = LevelOptions { resources: Some(vec![ana]), ..Default::default() };
    assert!(level(&p, &options).unwrap().delays.is_empty());
    let options = LevelOptions { tasks: Some(vec![p.tasks[0].uid, p.tasks[1].uid]), ..Default::default() };
    assert!(level(&p, &options).unwrap().delays.is_empty());
}

/// Seen in Microsoft Project on 2026-12-22: Level Selection levels the selected tasks among
/// themselves, as if no other task were there.
#[test]
fn chosen_tasks_are_leveled_among_themselves() {
    let mut p = tasks(&[2.0, 2.0, 4.0]);
    let ana = person(&mut p, "Ana", 0.0);
    for row in 1..=3 {
        assign(&mut p, row, ana, 1.0);
    }
    run(&mut p);
    let chosen = |p: &Project, rows: &[usize]| LevelOptions {
        tasks: Some(rows.iter().map(|r| p.tasks[r - 1].uid).collect()),
        ..Default::default()
    };
    // The second waits for the first, onto days the third, which was not chosen, also has.
    let r = level(&p, &chosen(&p, &[1, 2])).unwrap();
    assert!(r.unresolved.is_empty());
    let mut q = p.clone();
    apply(&mut q, &r);
    assert_eq!(
        [span(&q, 1), span(&q, 2), span(&q, 3)],
        ["01-05 08:00 > 01-06 17:00", "01-07 08:00 > 01-08 17:00", "01-05 08:00 > 01-08 17:00"]
    );
    // Of the second and third, the one with slack waits; the first keeps clashing with both.
    let r = level(&p, &chosen(&p, &[2, 3])).unwrap();
    let mut q = p.clone();
    apply(&mut q, &r);
    assert_eq!(
        [span(&q, 1), span(&q, 2), span(&q, 3)],
        ["01-05 08:00 > 01-06 17:00", "01-09 08:00 > 01-12 17:00", "01-05 08:00 > 01-08 17:00"]
    );
    // Leveling the first and third next takes back nothing of the second's wait.
    let r = level(&q, &chosen(&q, &[1, 3])).unwrap();
    apply(&mut q, &r);
    assert_eq!(
        [span(&q, 1), span(&q, 2), span(&q, 3)],
        ["01-09 08:00 > 01-12 17:00", "01-09 08:00 > 01-12 17:00", "01-05 08:00 > 01-08 17:00"]
    );
}

#[test]
fn one_chosen_task_or_tasks_of_different_people_have_nothing_to_level() {
    let (p, _, _) = two_clashes();
    for rows in [vec![1], vec![1, 4], vec![2, 3]] {
        let tasks = Some(rows.iter().map(|r: &usize| p.tasks[r - 1].uid).collect());
        let r = level(&p, &LevelOptions { tasks, ..Default::default() }).unwrap();
        assert!(r.delays.is_empty() && r.unresolved.is_empty(), "{rows:?}");
    }
    // A chosen pair that may not move stays, and their clash is reported.
    let mut fixed = p.clone();
    fixed.tasks[0].priority = 1000;
    fixed.tasks[1].priority = 1000;
    let tasks = Some(vec![p.tasks[0].uid, p.tasks[1].uid]);
    let r = level(&fixed, &LevelOptions { tasks, ..Default::default() }).unwrap();
    assert!(r.delays.is_empty() && !r.unresolved.is_empty());
}

/// Seen in Microsoft Project on 2026-12-22 with its Standard order: of two tasks that begin on
/// different days the later one waits, whatever their slack or priority.
#[test]
fn the_task_that_begins_later_waits() {
    // Rows: Pre, Late (after Pre), Early; then a long task that sets the end of the plan.
    let mut p = tasks(&[1.0, 3.0, 2.0, 8.0]);
    let ana = person(&mut p, "Ana", 0.0);
    fs(&mut p, 1, 2);
    assign(&mut p, 2, ana, 1.0);
    assign(&mut p, 3, ana, 1.0);
    run(&mut p);
    assert!(p.tasks[2].calc.total_slack > p.tasks[1].calc.total_slack);
    for less_important in [false, true] {
        let mut q = p.clone();
        if less_important {
            q.tasks[2].priority = 400;
        }
        let options = LevelOptions { order: LevelOrder::Standard, ..Default::default() };
        let r = level(&q, &options).unwrap();
        // Early goes on in one piece; Late starts when Early is finished.
        assert!(r.splits.is_empty() && r.unresolved.is_empty());
        apply(&mut q, &r);
        assert_eq!(span(&q, 3), "01-05 08:00 > 01-06 17:00");
        assert_eq!(span(&q, 2), "01-07 08:00 > 01-09 17:00");
    }
    // With priority put first, the less important early task stops for the later one.
    let mut q = p.clone();
    q.tasks[2].priority = 400;
    let r = level(&q, &LevelOptions { order: LevelOrder::PriorityStandard, ..Default::default() }).unwrap();
    assert_eq!(r.splits.iter().map(|s| s.0).collect::<Vec<_>>(), [q.tasks[2].uid]);
}

#[test]
fn of_tasks_that_begin_together_the_one_with_slack_then_the_less_important_waits() {
    let (mut p, _) = clash();
    p.tasks[0].priority = 400;
    let standard = LevelOptions { order: LevelOrder::Standard, ..Default::default() };
    let r = level(&p, &standard).unwrap();
    assert_eq!(r.delays.iter().map(|d| d.0).collect::<Vec<_>>(), [p.tasks[0].uid]);
    // A longer second task leaves the first with slack, which counts before priority.
    p.tasks[0].priority = 600;
    p.tasks[1].duration = Duration::days(4);
    run(&mut p);
    let r = level(&p, &standard).unwrap();
    assert_eq!(r.delays.iter().map(|d| d.0).collect::<Vec<_>>(), [p.tasks[0].uid]);
}

#[test]
fn three_tasks_at_once_end_up_one_after_another() {
    // The task that waits twice has to get past the night between its first wait and its second.
    let mut p = tasks(&[1.0, 1.0, 1.0]);
    let ana = person(&mut p, "Ana", 0.0);
    for row in 1..=3 {
        assign(&mut p, row, ana, 1.0);
    }
    run(&mut p);
    let r = level(&p, &LevelOptions::default()).unwrap();
    assert!(r.unresolved.is_empty(), "{:?}", r.unresolved);
    apply(&mut p, &r);
    assert_eq!(
        [span(&p, 1), span(&p, 2), span(&p, 3)],
        ["01-05 08:00 > 01-05 17:00", "01-06 08:00 > 01-06 17:00", "01-07 08:00 > 01-07 17:00"]
    );
}

#[test]
fn a_work_contour_shapes_the_days_and_the_load() {
    // Ten days in a bell: a tenth of the time each day.
    let mut p = tasks(&[10.0, 10.0]);
    let ana = person(&mut p, "Ana", 10.0);
    assign(&mut p, 1, ana, 1.0);
    assign(&mut p, 2, ana, 0.5);
    p.assignments[0].contour = Contour::Bell;
    p.assignments[0].work = 2400;
    p.tasks[0].percent_complete = 10.0;
    run(&mut p);
    let days: Vec<DayWork> = daily_work(&p).unwrap().into_iter().filter(|d| d.task == p.tasks[0].uid).collect();
    let minutes: Vec<f64> = days.iter().map(|d| d.minutes.round()).collect();
    assert_eq!(minutes, [48.0, 96.0, 192.0, 384.0, 480.0, 480.0, 384.0, 192.0, 96.0, 48.0]);
    // A tenth of the time is done: the first day and its work, as in Microsoft Project.
    close(days.iter().map(|d| d.actual_minutes).sum(), 48.0);
    close(days[0].actual_minutes, 48.0);
    close(days[1].actual_minutes, 0.0);
    assert_eq!((p.tasks[0].calc.actual_work, p.tasks[0].calc.percent_work_complete.round()), (48, 2.0));
    close(days.iter().map(|d| d.cost).sum(), 400.0);
    close(days[4].cost, 80.0);

    // With half time on the other task, Ana has too much only while the bell is above half:
    // from the fourth day through the seventh, one and a half at the peak.
    let over = overallocations(&p).unwrap();
    assert_eq!(over.first().unwrap().start, at("01-08 08:00"));
    assert_eq!(over.last().unwrap().finish, at("01-13 17:00"));
    close(over.iter().map(|o| o.units).fold(0.0, f64::max), 1.5);
    close(over.first().unwrap().units, 1.3);
}

/// Looking for overallocations day by day: two tasks that overlap count when the person is
/// asked for more than a day's work in a day, and not when both fit into the day. (Before
/// 2026-12-24 "Day by Day" ignored every overlap shorter than a day of the clock, which is
/// every overlap, and leveled nothing.)
#[test]
fn leveling_day_by_day_counts_what_is_too_much_for_the_day() {
    let (mut p, _) = clash();
    let by_day = LevelOptions { tolerance: 1440, ..LevelOptions::default() };
    let r = level(&p, &by_day).unwrap();
    assert!(r.unresolved.is_empty());
    apply(&mut p, &r);
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-06 17:00");
    assert_eq!(span(&p, 2), "01-07 08:00 > 01-08 17:00");

    // Two tasks at half time each on the same days: eight hours a day, nothing to level by the
    // day; by the minute neither, since half and half is one person.
    let mut q = tasks(&[2.0, 2.0]);
    let ben = person(&mut q, "Ben", 0.0);
    assign(&mut q, 1, ben, 1.0);
    assign(&mut q, 2, ben, 1.0);
    // The second lasts half a day and begins with the first: an overlap of four hours.
    q.tasks[0].duration = Duration::working(240);
    q.tasks[1].duration = Duration::working(240);
    run(&mut q);
    let exact = level(&q, &LevelOptions::default()).unwrap();
    assert_eq!(exact.delays.len(), 1);
    // Day by day the two half days are one day's work for one person.
    let r = level(&q, &by_day).unwrap();
    assert!(r.delays.is_empty() && r.unresolved.is_empty());
}

/// A plan of tasks that all begin on Monday 5 January, each with its days, the rows of its
/// people (1 = Ana, 2 = Ben) and its priority, leveled; the days of every task as `05-06`.
fn leveled(rows: &[(f64, &[usize], u32)], links: &[(usize, usize, LinkType)], options: &LevelOptions) -> String {
    let mut p = tasks(&rows.iter().map(|r| r.0).collect::<Vec<_>>());
    let people = [person(&mut p, "Ana", 0.0), person(&mut p, "Ben", 0.0)];
    for (i, (_, who, priority)) in rows.iter().enumerate() {
        for w in who.iter() {
            assign(&mut p, i + 1, people[w - 1], 1.0);
        }
        p.tasks[i].priority = *priority;
    }
    for (a, b, kind) in links {
        link(&mut p, *a, *b, *kind, Lag::default());
    }
    run(&mut p);
    let r = level(&p, options).unwrap();
    assert!(r.unresolved.is_empty());
    apply(&mut p, &r);
    let days = |row: usize| {
        let s = span(&p, row);
        format!("{}-{}", &s[3..5], &s[17..19])
    };
    (1..=rows.len()).map(days).collect::<Vec<_>>().join(" ")
}

/// Which task waits when tasks of one person begin together, as Microsoft Project levels them
/// (decision 184, read from 38 small plans on 2026-12-24). The last row of each plan is a
/// task of eight days that nobody is on: it gives the others slack.
#[test]
fn tasks_that_begin_together_wait_in_microsoft_projects_order() {
    use LinkType::*;
    let o = LevelOptions::default();
    let (ana, none): (&[usize], &[usize]) = (&[1], &[]);
    // A task that another waits for stays, though it has as much total slack as the others;
    // of the two that nothing waits for, the one with less slack goes first.
    let plan = [(2.0, ana, 500), (1.0, none, 500), (3.0, ana, 500), (4.0, ana, 500), (8.0, none, 500)];
    assert_eq!(leveled(&plan, &[(1, 2, Fs)], &o), "05-06 07-07 13-15 07-12 05-14");
    // Importance counts before the amount of slack: the more important task of two days goes
    // before the one of three days, which has less slack.
    let plan = [(3.0, ana, 500), (1.0, ana, 500), (2.0, none, 500), (2.0, ana, 700), (2.0, ana, 500), (8.0, none, 500)];
    assert_eq!(leveled(&plan, &[(2, 3, Fs)], &o), "08-12 05-05 06-07 06-07 13-14 05-14");
    // With equal importance the task with less slack goes first.
    let plan = [(2.0, ana, 500), (3.0, ana, 500), (1.0, ana, 500), (8.0, none, 500)];
    assert_eq!(leveled(&plan, &[], &o), "08-09 05-07 12-12 05-14");
}

/// A task that leads another task of the same person from start to start, or from finish to
/// finish, stays, though it has more slack than a third task; its follower waits longest.
#[test]
fn a_task_that_leads_the_persons_next_task_stays() {
    use LinkType::*;
    let o = LevelOptions::default();
    let (ana, ben, none): (&[usize], &[usize], &[usize]) = (&[1], &[2], &[]);
    for kind in [Ss, Ff] {
        let plan = [(2.0, ana, 500), (2.0, ana, 500), (2.0, ana, 500), (1.0, none, 500), (8.0, none, 500)];
        assert_eq!(leveled(&plan, &[(1, 2, kind), (3, 4, Fs)], &o), "05-06 09-12 07-08 09-09 05-14");
    }
    // Not when the follower is somebody else's: then the task with less slack goes first.
    let plan = [(2.0, ana, 500), (2.0, ben, 500), (2.0, ana, 500), (1.0, none, 500), (8.0, none, 500)];
    assert_eq!(leveled(&plan, &[(1, 2, Ss), (3, 4, Fs)], &o), "07-08 07-08 05-06 07-07 05-14");
    // Nor when the follower begins later than its leader: a task of one day that ends with
    // one of three days.
    let plan = [(3.0, ana, 500), (1.0, ana, 500), (2.0, ana, 500), (2.0, ana, 500), (8.0, none, 500)];
    assert_eq!(leveled(&plan, &[(1, 2, Ff), (3, 4, Fs)], &o), "07-09 14-14 05-06 12-13 05-14");
}

/// When a single person may not wait on a task, the task with more people goes first.
#[test]
fn without_single_waits_the_task_with_more_people_goes_first() {
    let (ana, ben, both, none): (&[usize], &[usize], &[usize], &[usize]) = (&[1], &[2], &[1, 2], &[]);
    let plan = [(2.0, ana, 500), (2.0, both, 500), (2.0, ben, 500), (8.0, none, 500)];
    let whole = LevelOptions { assignments: false, ..LevelOptions::default() };
    assert_eq!(leveled(&plan, &[], &whole), "07-08 05-06 07-08 05-14");
    // With single waits Ben waits for Ana on the task of both, and his own task goes first.
    assert_eq!(leveled(&plan, &[], &LevelOptions::default()), "05-06 07-08 05-06 05-14");
    // More important single tasks wait for it as well.
    let plan = [(3.0, both, 500), (2.0, ana, 500), (2.0, ben, 700), (1.0, both, 500), (8.0, none, 500)];
    assert_eq!(leveled(&plan, &[], &whole), "05-07 09-12 09-12 08-08 05-14");
}

#[test]
fn slack_is_counted_in_the_days_of_the_plan_or_the_task_not_in_those_of_its_people() {
    let mut p = tasks(&[1.0, 10.0]);
    // Ana works in the morning only: her day of work takes two, and leaves eight of the plan's days.
    let ana = person(&mut p, "Ana", 0.0);
    let mut own = Calendar::derived(90, "Ana", p.properties.calendar_uid);
    own.week = std::array::from_fn(|d| Some(if d < 5 { vec![Shift::hours(8, 12)] } else { vec![] }));
    p.calendars.push(own);
    p.resources[0].calendar_uid = Some(90);
    assign(&mut p, 1, ana, 1.0);
    run(&mut p);
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-06 12:00");
    // The start can wait until the morning of the 15th, 8 days on; the end until noon of the 16th or later.
    assert_eq!(slack(&p, 1), (8 * DAY, 8 * DAY));
    // With a calendar of its own the task counts in that.
    p.calendars.push(Calendar { uid: 91, name: "Round the clock".into(), ..Calendar::twenty_four_hours(91) });
    p.tasks[0].calendar_uid = Some(91);
    run(&mut p);
    assert!(p.tasks[0].calc.total_slack > 20 * DAY, "{:?}", p.tasks[0].calc);
}

/// Ana, who is off on Wednesday and Thursday and works until noon on Friday, and Ben, who has the plan's days, on one task.
fn different_days(days: f64, kind: TaskType) -> Project {
    let mut p = tasks(&[days]);
    p.tasks[0].task_type = kind;
    let (ana, ben) = (person(&mut p, "Ana", 0.0), person(&mut p, "Ben", 0.0));
    let mut own = Calendar::derived(90, "Ana", p.properties.calendar_uid);
    own.exceptions.push(CalendarException::holiday("Away", date("01-07"), date("01-08")));
    own.week[4] = Some(vec![Shift::hours(8, 12)]);
    p.calendars.push(own);
    p.resources[0].calendar_uid = Some(90);
    assign(&mut p, 1, ana, 1.0);
    assign(&mut p, 1, ben, 1.0);
    p
}

/// All of these are as Microsoft Project has them in the test plan `different-days`.
#[test]
fn people_with_different_days_each_work_in_their_own() {
    let mut p = different_days(4.0, TaskType::FixedUnits);
    run(&mut p);
    // Ben is done on Thursday. Ana needs until Tuesday noon, and somebody works for six days.
    assert_eq!((span(&p, 1).as_str(), p.tasks[0].calc.duration), ("01-05 08:00 > 01-13 12:00", 6 * DAY));
    let turns = scheduler::turns(&p).unwrap();
    assert_eq!([turns[0].finish, turns[1].finish], [at("01-13 12:00"), at("01-08 17:00")]);
    assert_eq!(p.tasks[0].duration.minutes, 4 * DAY);
}

#[test]
fn a_task_lasts_until_the_last_of_its_people_has_done_their_own_work() {
    let mut p = different_days(4.0, TaskType::FixedUnits);
    p.assignments[0].work = DAY;
    run(&mut p);
    assert_eq!((span(&p, 1).as_str(), p.tasks[0].calc.duration), ("01-05 08:00 > 01-08 17:00", 4 * DAY));
    let mut p = different_days(4.0, TaskType::FixedUnits);
    p.assignments[1].work = DAY;
    run(&mut p);
    assert_eq!((span(&p, 1).as_str(), p.tasks[0].calc.duration), ("01-05 08:00 > 01-13 12:00", 4 * DAY));
}

#[test]
fn a_task_of_fixed_duration_runs_by_the_days_of_the_plan() {
    let mut p = different_days(5.0, TaskType::FixedDuration);
    run(&mut p);
    assert_eq!((span(&p, 1).as_str(), p.tasks[0].calc.duration), ("01-05 08:00 > 01-09 17:00", 5 * DAY));
    // Also when the only one on it has other days.
    p.assignments.pop();
    run(&mut p);
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-09 17:00");
}

#[test]
fn a_lag_is_counted_in_the_days_of_the_plan_not_in_those_of_the_people() {
    // A begins on Monday the 5th and ends on Wednesday the 14th. B may begin two days before that, and Ana, who is on it,
    // works for an hour only on Wednesdays.
    let mut p = tasks(&[8.0, 3.0]);
    let ana = person(&mut p, "Ana", 0.0);
    let mut own = Calendar::derived(90, "Ana", p.properties.calendar_uid);
    own.week[2] = Some(vec![Shift::hours(8, 9)]);
    p.calendars.push(own);
    p.resources[0].calendar_uid = Some(90);
    assign(&mut p, 2, ana, 1.0);
    link(&mut p, 1, 2, LinkType::Fs, Lag::working(-2 * DAY));
    run(&mut p);
    assert_eq!(span(&p, 2), "01-13 08:00 > 01-16 16:00");
}

#[test]
fn a_task_on_which_somebody_begins_later_lasts_as_long_as_anybody_works() {
    // Ana is off on Wednesday and Thursday and works half of Friday, so of the time from Monday to Tuesday noon somebody works
    // on every day. When Ana begins a day later, that is still so, until she is done.
    let mut p = different_days(4.0, TaskType::FixedUnits);
    p.assignments[0].delay = DAY;
    run(&mut p);
    let turns = scheduler::turns(&p).unwrap();
    assert_eq!([turns[0].start, turns[0].finish], [at("01-06 08:00"), at("01-14 12:00")]);
    assert_eq!([turns[1].start, turns[1].finish], [at("01-05 08:00"), at("01-08 17:00")]);
    // Four days of Ben, half a Friday, Monday, Tuesday and half a Wednesday.
    assert_eq!((span(&p, 1).as_str(), p.tasks[0].calc.duration), ("01-05 08:00 > 01-14 12:00", 7 * DAY));
    // Half of that is Thursday noon, when Ana has done one of her four days.
    p.tasks[0].percent_complete = 50.0;
    run(&mut p);
    assert_eq!(progress(&p).unwrap()[0].unwrap().minutes, 3.5 * DAY as f64);
    close(scheduler::turns(&p).unwrap()[0].done, DAY as f64);
}

/// `"stop > resume"`, to the second.
fn stopped(stop: NaiveDateTime, resume: NaiveDateTime) -> String {
    format!("{} > {}", stop.format("%m-%d %H:%M:%S"), resume.format("%m-%d %H:%M:%S"))
}

#[test]
fn progress_stops_where_the_work_has_come_to() {
    let come_to = |percent: f64| {
        let mut p = tasks(&[3.0]);
        p.tasks[0].percent_complete = percent;
        if percent == 0.0 {
            p.tasks[0].actual_start = Some(at("01-05 08:00"));
        }
        run(&mut p);
        let far = progress(&p).unwrap()[0].unwrap();
        (far.minutes, stopped(far.stop, far.resume))
    };
    assert_eq!(come_to(0.0), (0.0, "01-05 08:00:00 > 01-05 08:00:00".into()));
    // At the end of a morning or of a day it goes on after the break.
    assert_eq!(come_to(50.0), (720.0, "01-06 12:00:00 > 01-06 13:00:00".into()));
    // In the middle of the work: to the tenth of a minute, as Microsoft Project has it.
    assert_eq!(come_to(33.0), (475.2, "01-05 16:55:12 > 01-05 16:55:12".into()));
    assert_eq!(come_to(100.0), (1440.0, "01-07 17:00:00 > 01-07 17:00:00".into()));
    // Nothing of a task that has not begun, nor of a phase.
    let mut p = tasks(&[1.0, 1.0]);
    levels(&mut p, &[1, 2]);
    run(&mut p);
    assert_eq!(progress(&p).unwrap(), [None, None]);
}

#[test]
fn everybody_has_done_what_lies_before_that_moment() {
    // Ana works three days; Ben has Tuesday off and ends a day later. Half of the four days in which somebody works is two
    // days: by Tuesday evening Ana has done two of her three, and Ben one.
    let mut p = tasks(&[3.0]);
    let (ana, ben) = (person(&mut p, "Ana", 10.0), person(&mut p, "Ben", 10.0));
    let mut own = Calendar::derived(90, "Ben", p.properties.calendar_uid);
    own.exceptions.push(CalendarException::holiday("Off", date("01-06"), date("01-06")));
    p.calendars.push(own);
    p.resources[1].calendar_uid = Some(90);
    assign(&mut p, 1, ana, 1.0);
    assign(&mut p, 1, ben, 1.0);
    p.tasks[0].percent_complete = 50.0;
    run(&mut p);
    assert_eq!(span(&p, 1), "01-05 08:00 > 01-08 17:00");
    let far = progress(&p).unwrap()[0].unwrap();
    assert_eq!((far.minutes, stopped(far.stop, far.resume).as_str()), (960.0, "01-06 17:00:00 > 01-07 08:00:00"));
    let turns = turns(&p).unwrap();
    close(turns[0].done, 960.0);
    close(turns[1].done, 480.0);
    assert_eq!(stopped(turns[1].stop, turns[1].resume), "01-05 17:00:00 > 01-07 08:00:00");
    close(turns[0].spent + turns[1].spent, 240.0);
}
