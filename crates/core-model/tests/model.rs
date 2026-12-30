use core_model::workrules::{self, WorkEdit};
use core_model::*;
use proptest::prelude::*;

fn project(levels: &[u32]) -> Project {
    let mut p = Project::new("T", NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
    for (i, l) in levels.iter().enumerate() {
        let uid = p.alloc_uid();
        let mut t = Task::new(uid, &format!("T{}", i + 1), Duration::days(1));
        t.outline_level = *l;
        p.tasks.push(t);
    }
    p.normalize_outline();
    p
}

fn uid(p: &Project, row: usize) -> Uid {
    p.tasks[row - 1].uid
}

fn levels(p: &Project) -> Vec<u32> {
    p.tasks.iter().map(|t| t.outline_level).collect()
}

/// A project with one 5-day task and `units.len()` people on it.
fn staffed(kind: TaskType, effort: bool, units: &[f64]) -> (Project, Uid) {
    let mut p = project(&[1]);
    let t = uid(&p, 1);
    p.tasks[0].duration = Duration::days(5);
    p.tasks[0].task_type = kind;
    p.tasks[0].effort_driven = effort;
    for (i, u) in units.iter().enumerate() {
        let r = p.alloc_uid();
        p.resources.push(Resource::work(r, &format!("R{i}"), 10.0));
        let mut a = Assignment::new(p.alloc_uid(), t, r, *u);
        a.work = (2400.0 * u) as i64;
        p.assignments.push(a);
    }
    (p, t)
}

#[test]
fn outline_numbers_follow_levels() {
    let p = project(&[1, 2, 3, 3, 2, 1, 2]);
    assert_eq!(p.outline_numbers(), ["1", "1.1", "1.1.1", "1.1.2", "1.2", "2", "2.1"]);
}

#[test]
fn normalize_clamps_jumps() {
    assert_eq!(levels(&project(&[3, 5, 1, 4])), [1, 2, 1, 2]);
    assert_eq!(levels(&project(&[1, 4, 4, 3, 5, 1])), [1, 2, 2, 2, 3, 1]);
    assert_eq!(levels(&project(&[0, 1, 2])), [1, 1, 2]);
}

#[test]
fn subtree_and_parents() {
    let p = project(&[1, 2, 3, 2, 1]);
    assert_eq!(p.subtree(0), 0..4);
    assert_eq!(p.subtree(1), 1..3);
    assert_eq!(p.parents(), [None, Some(0), Some(1), Some(0), None]);
    assert!(p.is_summary(0) && p.is_summary(1) && !p.is_summary(4));
}

#[test]
fn indent_moves_subtree_and_undoes() {
    let mut p = project(&[1, 1, 2]);
    let mut h = History::default();
    let u = uid(&p, 2);
    h.execute(&mut p, "Indent", Command::Indent { uids: vec![u] }).unwrap();
    assert_eq!(levels(&p), [1, 2, 3]);
    h.undo(&mut p).unwrap();
    assert_eq!(levels(&p), [1, 1, 2]);
    h.redo(&mut p).unwrap();
    assert_eq!(levels(&p), [1, 2, 3]);
}

#[test]
fn first_task_cannot_be_indented() {
    let mut p = project(&[1, 1]);
    let u = uid(&p, 1);
    assert!(Command::Indent { uids: vec![u] }.apply(&mut p).is_err());
}

#[test]
fn outdent_adopts_following_siblings() {
    let mut p = project(&[1, 2, 2]);
    let u = uid(&p, 2);
    Command::Outdent { uids: vec![u] }.apply(&mut p).unwrap();
    assert_eq!(levels(&p), [1, 1, 2]);
    assert!(p.is_summary(1));
}

#[test]
fn indenting_drops_links_to_the_new_parent() {
    let mut p = project(&[1, 1]);
    let (a, b) = (uid(&p, 1), uid(&p, 2));
    p.tasks[1].predecessors.push(Dependency::fs(a));
    let inverse = Command::Indent { uids: vec![b] }.apply(&mut p).unwrap();
    assert!(p.tasks[1].predecessors.is_empty());
    inverse.apply(&mut p).unwrap();
    assert_eq!(p.tasks[1].predecessors.len(), 1);
}

#[test]
fn delete_takes_subtree_links_and_assignments() {
    let (mut p, t) = staffed(TaskType::FixedUnits, false, &[1.0]);
    let next = p.alloc_uid();
    let mut b = Task::new(next, "B", Duration::days(1));
    b.predecessors.push(Dependency::fs(t));
    p.tasks.push(b);
    let before = p.clone();
    let inverse = Command::DeleteTasks { uids: vec![t] }.apply(&mut p).unwrap();
    assert_eq!(p.tasks.len(), 1);
    assert!(p.assignments.is_empty() && p.tasks[0].predecessors.is_empty());
    inverse.apply(&mut p).unwrap();
    assert_eq!(p, before);
}

#[test]
fn moving_a_block_keeps_its_children() {
    let mut p = project(&[1, 2, 1, 1]);
    let u = uid(&p, 1);
    let to = p.tasks.len();
    Command::MoveTask { uid: u, to }.apply(&mut p).unwrap();
    let names: Vec<_> = p.tasks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["T3", "T4", "T1", "T2"]);
    assert_eq!(levels(&p), [1, 1, 1, 2]);
}

#[test]
fn links_to_self_or_parent_are_refused() {
    let mut p = project(&[1, 2, 1]);
    let (a, b, c) = (uid(&p, 1), uid(&p, 2), uid(&p, 3));
    for (pred, succ) in [(a, a), (a, b), (b, a)] {
        let c = Command::SetLink { successor: succ, link: Dependency::fs(pred) };
        assert!(c.apply(&mut p).is_err());
    }
    Command::SetLink { successor: c, link: Dependency::fs(a) }.apply(&mut p).unwrap();
}

#[test]
fn predecessor_text_round_trips() {
    let mut p = project(&[1, 1, 1, 1]);
    let parsed = p.parse_predecessors("1, 2SS+2d; 3ff-50%").unwrap();
    p.tasks[3].predecessors = parsed.clone();
    let text = p.format_predecessors(&p.tasks[3]);
    assert_eq!(text, "1,2SS+2 days,3FF-50%");
    assert_eq!(p.parse_predecessors(&text).unwrap(), parsed);
    for bad in ["9", "0", "x", "1XX", "1,1", "1FS+zz"] {
        assert!(p.parse_predecessors(bad).is_err(), "{bad}");
    }
}

#[test]
fn elapsed_lag_parses() {
    let l = Lag::parse("+1.5ed", &TimeSettings::default()).unwrap();
    assert_eq!((l.value, l.kind), (2160, LagKind::Elapsed));
}

#[test]
fn failed_batch_changes_nothing() {
    let mut p = project(&[1, 1]);
    let before = p.clone();
    let mut t = p.tasks[0].clone();
    t.name = "changed".into();
    let batch = Command::Batch {
        commands: vec![
            Command::SetTask { task: Box::new(t) },
            Command::DeleteTasks { uids: vec![9999] },
        ],
    };
    assert!(batch.apply(&mut p).is_err());
    assert_eq!(p, before);
}

#[test]
fn baselines_set_and_clear() {
    let mut p = project(&[1, 1]);
    let before = p.clone();
    let one = uid(&p, 1);
    let inverse =
        Command::SetBaseline { number: 3, uids: Some(vec![one]) }.apply(&mut p).unwrap();
    assert!(p.tasks[0].baseline(3).is_some() && p.tasks[1].baseline(3).is_none());
    assert!(Command::SetBaseline { number: 11, uids: None }.apply(&mut p).is_err());
    Command::ClearBaseline { number: 3, uids: None }.apply(&mut p).unwrap();
    assert_eq!(p, before);
    drop(inverse);
}

#[test]
fn calendar_loops_are_refused() {
    let mut p = project(&[]);
    let mut c = p.calendars[0].clone();
    c.base_uid = Some(1);
    assert!(Command::PutCalendar { calendar: Box::new(c) }.apply(&mut p).is_err());
    let uid = p.alloc_uid();
    let d = Calendar::derived(uid, "Ana", 1);
    Command::PutCalendar { calendar: Box::new(d) }.apply(&mut p).unwrap();
    assert!(Command::DeleteCalendar { uid: 1 }.apply(&mut p).is_err());
}

#[test]
fn fixed_units_duration_changes_work() {
    let (p, t) = staffed(TaskType::FixedUnits, false, &[1.0, 0.5]);
    let (task, a) = workrules::apply(&p, t, WorkEdit::Duration(4800)).unwrap();
    assert_eq!((task.duration.minutes, a[0].work, a[1].work), (4800, 4800, 2400));
}

#[test]
fn fixed_units_work_changes_duration() {
    let (p, t) = staffed(TaskType::FixedUnits, false, &[1.0]);
    let (task, _) = workrules::apply(&p, t, WorkEdit::Work(1200)).unwrap();
    assert_eq!(task.duration.minutes, 1200);
}

#[test]
fn fixed_duration_work_changes_units() {
    let (p, t) = staffed(TaskType::FixedDuration, false, &[1.0]);
    let (task, a) = workrules::apply(&p, t, WorkEdit::Work(1200)).unwrap();
    assert_eq!(task.duration.minutes, 2400);
    assert!((a[0].units - 0.5).abs() < 1e-9);
}

#[test]
fn fixed_work_duration_changes_units() {
    let (p, t) = staffed(TaskType::FixedWork, true, &[1.0]);
    let (_, a) = workrules::apply(&p, t, WorkEdit::Duration(4800)).unwrap();
    assert_eq!(a[0].work, 2400);
    assert!((a[0].units - 0.5).abs() < 1e-9);
}

#[test]
fn effort_driven_add_halves_the_duration() {
    let (mut p, t) = staffed(TaskType::FixedUnits, true, &[1.0]);
    let r = p.alloc_uid();
    p.resources.push(Resource::work(r, "New", 0.0));
    let a = Assignment::new(p.alloc_uid(), t, r, 1.0);
    let (task, list) = workrules::apply(&p, t, WorkEdit::Add(Box::new(a))).unwrap();
    assert_eq!(task.duration.minutes, 1200);
    assert_eq!(list.iter().map(|a| a.work).sum::<i64>(), 2400);
}

#[test]
fn plain_add_keeps_duration_and_adds_work() {
    let (mut p, t) = staffed(TaskType::FixedUnits, false, &[1.0]);
    let r = p.alloc_uid();
    p.resources.push(Resource::work(r, "New", 0.0));
    let a = Assignment::new(p.alloc_uid(), t, r, 1.0);
    let (task, list) = workrules::apply(&p, t, WorkEdit::Add(Box::new(a))).unwrap();
    assert_eq!(task.duration.minutes, 2400);
    assert_eq!(list.iter().map(|a| a.work).sum::<i64>(), 4800);
}

#[test]
fn effort_driven_remove_stretches_the_task() {
    let (p, t) = staffed(TaskType::FixedUnits, true, &[1.0, 1.0]);
    let gone = p.assignments[0].uid;
    let (task, list) = workrules::apply(&p, t, WorkEdit::Remove(gone)).unwrap();
    assert_eq!((task.duration.minutes, list.len(), list[0].work), (4800, 1, 4800));
}

#[test]
fn rate_tables_pick_the_row_in_force() {
    let mut r = Resource::work(1, "A", 10.0);
    let from = NaiveDate::from_ymd_opt(2026, 7, 1).unwrap().and_hms_opt(0, 0, 0).unwrap();
    r.rate_tables[0].push(CostRate { from: Some(from), standard: 20.0, ..Default::default() });
    assert_eq!(r.rate_at(0, from - chrono::Duration::days(1)).standard, 10.0);
    assert_eq!(r.rate_at(0, from).standard, 20.0);
}

#[test]
fn project_survives_json() {
    let (p, _) = staffed(TaskType::FixedWork, true, &[1.0]);
    let text = serde_json::to_string(&p).unwrap();
    assert_eq!(serde_json::from_str::<Project>(&text).unwrap(), p);
}

/// Undoes everything, expecting `start`, then redoes everything, expecting what was there.
fn there_and_back(h: &mut History, p: &mut Project, start: &Project) {
    let end = p.clone();
    while h.undo(p).unwrap().is_some() {}
    assert_eq!(p.tasks, start.tasks);
    while h.redo(p).unwrap().is_some() {}
    assert_eq!(p.tasks, end.tasks);
}

/// Links that join a summary to a task inside it, which no edit may leave behind.
fn impossible_links(p: &Project) -> usize {
    let links = p.tasks.iter().flat_map(|t| t.predecessors.iter().map(|d| (d.predecessor, t.uid)));
    links.filter(|(a, b)| p.check_link(*a, *b).is_err()).count()
}

/// Found by `undo_redo_is_exact`: a row put in at the top level among deeper ones.
#[test]
fn a_row_among_deeper_ones_keeps_links_and_undo() {
    let mut p = project(&[1, 2, 2, 1, 2, 3, 1, 1]);
    let start = p.clone();
    let mut h = History::default();
    let (t1, t2, t3, t6) = (uid(&p, 1), uid(&p, 2), uid(&p, 3), uid(&p, 6));
    let link = |to, from| Command::SetLink { successor: to, link: Dependency::fs(from) };
    h.execute(&mut p, "Link", link(t6, t2)).unwrap();
    h.execute(&mut p, "Move", Command::MoveTask { uid: t1, to: 5 }).unwrap();
    assert_eq!(levels(&p), [1, 2, 3, 4, 4, 3, 1, 1]);
    let new = Task::new(p.alloc_uid(), "new", Duration::days(1));
    h.execute(&mut p, "Insert", Command::InsertTasks { index: 3, tasks: vec![new] }).unwrap();
    // The rows below go under the new one side by side, not under each other.
    assert_eq!(levels(&p), [1, 2, 3, 1, 2, 2, 2, 1, 1]);
    h.execute(&mut p, "Link", link(t6, t3)).unwrap();
    assert_eq!(p.task(t6).unwrap().predecessors, [Dependency::fs(t2), Dependency::fs(t3)]);
    assert_eq!(impossible_links(&p), 0);
    there_and_back(&mut h, &mut p, &start);
}

/// A file can hold a link no edit would make. Taking it out, or any other edit, can be undone.
#[test]
fn undo_brings_back_what_an_edit_would_refuse() {
    let mut p = project(&[1, 2, 1]);
    let (summary, child, other) = (uid(&p, 1), uid(&p, 2), uid(&p, 3));
    p.tasks[1].predecessors = vec![Dependency::fs(summary)];
    let start = p.clone();
    let put = |t: Task| Command::SetTask { task: Box::new(t) };
    let clean = Task { predecessors: vec![], ..p.tasks[1].clone() };
    let mut lagged = Dependency::fs(other);
    lagged.kind = LinkType::Ss;
    for commands in [
        vec![Command::RemoveLink { predecessor: summary, successor: child }],
        vec![put(clean.clone())],
        vec![Command::SetTaskWork { task: Box::new(clean), assignments: vec![] }],
        vec![
            Command::SetLink { successor: child, link: Dependency::fs(other) },
            Command::SetLink { successor: child, link: lagged },
        ],
    ] {
        let mut h = History::default();
        for c in commands {
            h.execute(&mut p, "step", c).unwrap();
        }
        there_and_back(&mut h, &mut p, &start);
        while h.undo(&mut p).unwrap().is_some() {}
    }
}

/// Copied rows can bring a link that is impossible where they land; it goes, as with a move.
#[test]
fn inserted_rows_lose_links_to_their_own_summary() {
    let mut p = project(&[1]);
    let start = p.clone();
    let mut h = History::default();
    let a = Task::new(p.alloc_uid(), "a", Duration::days(1));
    let mut b = Task::new(p.alloc_uid(), "b", Duration::days(1));
    b.outline_level = 3;
    b.predecessors = vec![Dependency::fs(a.uid), Dependency::fs(uid(&p, 1))];
    h.execute(&mut p, "Paste", Command::InsertTasks { index: 1, tasks: vec![a, b] }).unwrap();
    assert_eq!(levels(&p), [1, 1, 2]);
    assert_eq!(p.tasks[2].predecessors, [Dependency::fs(uid(&p, 1))]);
    there_and_back(&mut h, &mut p, &start);
}

proptest! {
    /// Any run of edits undoes to exactly the start and redoes to exactly the end.
    #[test]
    fn undo_redo_is_exact(steps in proptest::collection::vec((0u8..10, 0usize..8, 0usize..8), 1..25)) {
        let mut p = project(&[1, 2, 2, 1, 2, 3, 1, 1]);
        let start = p.clone();
        let mut h = History::default();
        for (kind, a, b) in steps {
            if p.tasks.is_empty() { break; }
            let ua = p.tasks[a % p.tasks.len()].uid;
            let ub = p.tasks[b % p.tasks.len()].uid;
            let c = match kind {
                0 => Command::Indent { uids: vec![ua] },
                1 => Command::Outdent { uids: vec![ua, ub] },
                2 => Command::DeleteTasks { uids: vec![ua] },
                3 => Command::MoveTask { uid: ua, to: b },
                4 => Command::SetLink { successor: ua, link: Dependency::fs(ub) },
                5 => { let u = p.alloc_uid(); Command::InsertTasks { index: a, tasks: vec![Task::new(u, "new", Duration::days(1))] } }
                6 => Command::SetBaseline { number: (a % 11) as u8, uids: None },
                7 => {
                    let mut t = Task::new(p.alloc_uid(), "new", Duration::days(1));
                    t.outline_level = 1 + (b % 4) as u32;
                    t.predecessors = vec![Dependency::fs(ub)];
                    Command::InsertTasks { index: a, tasks: vec![t] }
                }
                8 => match p.tasks[a % p.tasks.len()].predecessors.first() {
                    Some(d) => Command::RemoveLink { predecessor: d.predecessor, successor: ua },
                    None => continue,
                },
                _ => Command::SetTask { task: Box::new(Task { name: format!("n{b}"), ..p.task(ua).unwrap().clone() }) },
            };
            let refused = h.execute(&mut p, "step", c).is_err();
            prop_assert!(!(kind == 9 && refused));
            prop_assert!(p.validate().is_ok());
            prop_assert_eq!(impossible_links(&p), 0);
        }
        let end = p.clone();
        while h.undo(&mut p).unwrap().is_some() {}
        prop_assert_eq!(&p.tasks, &start.tasks);
        while h.redo(&mut p).unwrap().is_some() {}
        prop_assert_eq!(&p.tasks, &end.tasks);
    }
}

#[test]
fn splits_are_set_checked_and_undone() {
    let mut p = project(&[1, 1]);
    let (a, b) = (uid(&p, 1), uid(&p, 2));
    p.tasks[0].duration = Duration::days(5);
    let before = p.clone();
    // A plan without splits is saved as it always was.
    assert!(!serde_json::to_string(&p).unwrap().contains("splits"));

    let two = vec![Split::new(480, 960), Split { after: 1440, gap: 480, leveled: true }];
    let inverse =
        Command::SetSplits { splits: vec![(a, two.clone()), (b, vec![])] }.apply(&mut p).unwrap();
    assert_eq!(p.tasks[0].splits, two);
    let json = serde_json::to_string(&p).unwrap();
    assert!(json.contains(r#""splits":[{"after":480,"gap":960},{"after":1440,"gap":480,"leveled":true}]"#));
    assert_eq!(serde_json::from_str::<Project>(&json).unwrap(), p);
    inverse.apply(&mut p).unwrap();
    assert_eq!(p, before);

    // Out of order, at the very start, or without a length: refused, and nothing changes.
    for bad in [
        vec![Split::new(960, 480), Split::new(480, 480)],
        vec![Split::new(480, 480), Split::new(480, 60)],
        vec![Split::new(0, 480)],
        vec![Split::new(480, 0)],
    ] {
        assert!(Command::SetSplits { splits: vec![(a, bad.clone())] }.apply(&mut p).is_err());
        let mut broken = p.clone();
        broken.tasks[0].splits = bad;
        assert!(broken.validate().is_err());
    }
    assert!(Command::SetSplits { splits: vec![(999, vec![])] }.apply(&mut p).is_err());
    assert_eq!(p, before);

    // A split past the end of the work is kept out of the way and can be trimmed off.
    p.tasks[0].splits = vec![Split::new(480, 480), Split::new(5 * 480, 480), Split::new(9 * 480, 480)];
    p.validate().unwrap();
    assert_eq!(p.tasks[0].live_splits().count(), 1);
    p.tasks[0].trim_splits();
    assert_eq!(p.tasks[0].splits, [Split::new(480, 480)]);
    // Without calculated parts a task is one stretch from its start to its finish.
    assert_eq!(p.tasks[0].parts().len(), 1);
}

#[test]
fn a_work_contour_stretches_the_task_or_cuts_the_work() {
    // Back loaded gets six tenths of full-time work done: the same work takes 2400 / 0.6.
    let (mut p, t) = staffed(TaskType::FixedUnits, false, &[1.0]);
    let uid = p.assignments[0].uid;
    let (task, a) = workrules::apply(&p, t, WorkEdit::Contour(uid, Contour::BackLoaded)).unwrap();
    assert_eq!((task.duration.minutes, a[0].work, a[0].units), (4000, 2400, 1.0));
    // From there, a longer task is more work in proportion, and flat again is the old length.
    Command::SetTaskWork { task: Box::new(task), assignments: a }.apply(&mut p).unwrap();
    let (task, a) = workrules::apply(&p, t, WorkEdit::Duration(8000)).unwrap();
    assert_eq!((task.duration.minutes, a[0].work), (8000, 4800));
    let (task, _) = workrules::apply(&p, t, WorkEdit::Contour(uid, Contour::Flat)).unwrap();
    assert_eq!(task.duration.minutes, 2400);
    // New units: the duration follows the pace.
    let (task, _) = workrules::apply(&p, t, WorkEdit::Units(uid, 0.5)).unwrap();
    assert_eq!(task.duration.minutes, 8000);

    // A fixed duration keeps its length and does less work; given work then sets the peak units.
    let (mut p, t) = staffed(TaskType::FixedDuration, false, &[1.0]);
    let uid = p.assignments[0].uid;
    let (task, a) = workrules::apply(&p, t, WorkEdit::Contour(uid, Contour::Bell)).unwrap();
    assert_eq!((task.duration.minutes, a[0].work), (2400, 1200));
    Command::SetTaskWork { task: Box::new(task), assignments: a }.apply(&mut p).unwrap();
    let (_, a) = workrules::apply(&p, t, WorkEdit::Work(600)).unwrap();
    assert!((a[0].units - 0.5).abs() < 1e-9);

    // Every contour's steps, and the part of the work in a stretch of the time.
    let shares: Vec<f64> = Contour::ALL.iter().map(|c| c.share()).collect();
    assert_eq!(shares, [1.0, 0.6, 0.6, 0.5, 0.5, 0.5, 0.5, 0.7]);
    assert!((Contour::BackLoaded.between(0.0, 0.3) - 50.0 / 600.0).abs() < 1e-12);
    assert!((Contour::Turtle.between(0.0, 1.0) - 1.0).abs() < 1e-12);
    assert!((Contour::Flat.between(0.25, 0.5) - 0.25).abs() < 1e-12);
}
