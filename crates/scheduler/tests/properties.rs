mod common;
use common::*;
use core_model::*;
use proptest::prelude::*;
use scheduler::*;

fn kind(k: u8) -> LinkType {
    [LinkType::Fs, LinkType::Ss, LinkType::Ff, LinkType::Sf][usize::from(k % 4)]
}

/// Up to 14 tasks with forward-only links, so never a cycle.
fn network() -> impl Strategy<Value = Project> {
    let task = 0u8..12;
    let edge = (0usize..14, 0usize..14, any::<u8>(), -3i64..5);
    (prop::collection::vec(task, 2..14), prop::collection::vec(edge, 0..20)).prop_map(|(d, l)| {
        let mut p = tasks(&d.iter().map(|x| f64::from(*x) / 2.0).collect::<Vec<_>>());
        for (a, b, k, lag) in l {
            let (a, b) = (a.min(b), a.max(b));
            if a < b && b < p.tasks.len() {
                let from = p.tasks[a].uid;
                if p.tasks[b].predecessors.iter().all(|x| x.predecessor != from) {
                    link(&mut p, a + 1, b + 1, kind(k), Lag::working(lag * 240));
                }
            }
        }
        p
    })
}

fn minutes() -> impl Strategy<Value = NaiveDateTime> {
    (0i64..60 * 24 * 60).prop_map(|m| at("01-01 00:00") + chrono::Duration::minutes(m))
}

proptest! {
    #[test]
    fn adding_then_measuring_agrees(t in minutes(), n in 0i64..20_000, cal in 1u32..4) {
        let all = [Calendar::standard(1), Calendar::twenty_four_hours(2), Calendar::night_shift(3)];
        let c = WorkTime::new(&all, cal).unwrap();
        prop_assert_eq!(c.working_duration_between(t, c.add_working_duration(t, n)), n);
        prop_assert_eq!(c.working_duration_between(c.subtract_working_duration(t, n), t), n);
    }

    #[test]
    fn schedules_obey_every_link(mut p in network()) {
        let report = schedule(&mut p).unwrap();
        let start = p.properties.start;
        let c = WorkTime::new(&p.calendars, 1).unwrap();
        for t in &p.tasks {
            let held = t.predecessors.iter().any(|d| d.kind != LinkType::Ff);
            prop_assert!((held || t.calc.start >= start) && t.calc.finish >= t.calc.start);
            prop_assert!(t.calc.finish <= report.finish);
            prop_assert_eq!(c.working_duration_between(t.calc.start, t.calc.finish), t.duration.minutes);
            for d in &t.predecessors {
                let q = &p.task(d.predecessor).unwrap().calc;
                let (from, to) = match d.kind {
                    LinkType::Fs => (q.finish, t.calc.start),
                    LinkType::Ss => (q.start, t.calc.start),
                    LinkType::Ff => (q.finish, t.calc.finish),
                    LinkType::Sf => (q.start, t.calc.finish),
                };
                prop_assert!(c.working_duration_between(from, to) >= d.lag.value);
            }
        }
    }

    #[test]
    fn slack_is_never_negative_without_constraints(mut p in network()) {
        schedule(&mut p).unwrap();
        for t in &p.tasks {
            prop_assert!(t.calc.total_slack >= 0, "{:?}", t.calc);
            prop_assert!(t.calc.free_slack >= 0);
        }
        // Something always decides the end date.
        prop_assert!(p.tasks.iter().any(|t| t.calc.critical));
    }

    #[test]
    fn delaying_by_total_slack_keeps_the_end(mut p in network(), pick in 0usize..14) {
        let end = schedule(&mut p).unwrap().finish;
        let i = pick % p.tasks.len();
        let late = p.tasks[i].calc.late_start;
        if late > p.tasks[i].calc.start {
            p.tasks[i].constraint = ConstraintType::Snet;
            p.tasks[i].constraint_date = Some(late);
            prop_assert_eq!(schedule(&mut p).unwrap().finish, end);
        }
    }

    #[test]
    fn rescheduling_is_stable(mut p in network()) {
        schedule(&mut p).unwrap();
        let once = p.clone();
        schedule(&mut p).unwrap();
        prop_assert_eq!(p, once);
    }

    #[test]
    fn leveling_leaves_nobody_overbooked(mut p in network(), who in prop::collection::vec(0u8..3, 14)) {
        let people = [person(&mut p, "X", 0.0), person(&mut p, "Y", 0.0)];
        for row in 1..=p.tasks.len() {
            if let Some(r) = people.get(usize::from(who[row - 1])) {
                assign(&mut p, row, *r, 1.0);
            }
        }
        schedule(&mut p).unwrap();
        let r = level(&p, &LevelOptions::default()).unwrap();
        Command::SetLevelingDelays { delays: r.delays }.apply(&mut p).unwrap();
        Command::SetSplits { splits: r.splits }.apply(&mut p).unwrap();
        schedule(&mut p).unwrap();
        prop_assert_eq!(overallocations(&p).unwrap(), r.unresolved);
        // The work of every task is still all there, whatever was split.
        let c = WorkTime::new(&p.calendars, 1).unwrap();
        for t in &p.tasks {
            let worked: i64 = t.parts().iter().map(|x| c.working_duration_between(x.start, x.finish)).sum();
            prop_assert_eq!(worked, t.duration.minutes, "{}", t.name);
        }
    }

    #[test]
    fn any_links_either_schedule_or_name_a_real_loop(
        links in prop::collection::vec((0usize..8, 0usize..8), 0..16)
    ) {
        let mut p = tasks(&[1.0; 8]);
        for (a, b) in links {
            if a != b { fs(&mut p, a + 1, b + 1); }
        }
        if let Err(ScheduleError::Cycle { path }) = schedule(&mut p) {
            prop_assert_eq!(path.first(), path.last());
            for w in path.windows(2) {
                let next = p.task(w[1].0).unwrap();
                prop_assert!(next.predecessors.iter().any(|d| d.predecessor == w[0].0));
            }
        }
    }
}
