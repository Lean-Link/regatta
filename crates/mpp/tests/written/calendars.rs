//! Calendars: their days, exceptions and work weeks, which of them there are, and whose days are somebody's own.

use super::*;
use core_model::{Calendar, CalendarException, DayHours, Recurrence, Resource, Shift, Uid, WorkWeek};

fn day(text: &str) -> chrono::NaiveDate {
    text.parse().unwrap()
}
fn hours(list: &[(u32, u32)]) -> DayHours {
    list.iter().map(|(a, b)| Shift::new(*a, *b)).collect()
}
fn off(name: &str, from: &str, to: &str) -> CalendarException {
    CalendarException::holiday(name, day(from), day(to))
}
fn repeats(x: CalendarException, recurrence: Recurrence) -> CalendarException {
    CalendarException { recurrence, ..x }
}
fn week(name: &str, from: &str, to: &str, days: &[(usize, DayHours)]) -> WorkWeek {
    let mut week = [const { None }; 7];
    days.iter().for_each(|(d, h)| week[*d] = Some(h.clone()));
    WorkWeek { name: name.into(), from: day(from), to: day(to), week }
}
const ANA: Uid = 11;
const BEN: Uid = 12;
const SITE: Uid = 40;
const OWN: Uid = 41;

/// Six tasks from Monday the 5th of January: Dig (Ana), Pour (Ana and Ben), Cure (nobody), Site (by the calendar Site), Both (Ben, by
/// the calendar Site), Last. Ana has days of her own in the plan; Ben has not.
fn yard(p: &mut Project) {
    let mut site = Calendar { uid: SITE, name: "Site".into(), ..Calendar::standard(SITE) };
    for day in &mut site.week[..4] {
        *day = Some(hours(&[(420, 660), (690, 990)]));
    }
    site.week[4] = Some(vec![]);
    site.exceptions.push(off("Holiday", "2026-01-14", "2026-01-15"));
    site.work_weeks.push(week("Winter", "2026-01-19", "2026-01-30", &[(0, hours(&[(540, 720)])), (4, hours(&[(480, 720)]))]));
    let mut own = Calendar::derived(OWN, "Ana", 1);
    own.week[4] = Some(hours(&[(480, 720)]));
    own.exceptions.push(off("Dentist", "2026-01-07", "2026-01-07"));
    p.calendars.extend([site, own]);
    for (i, (name, n)) in [("Dig", 5), ("Pour", 4), ("Cure", 5), ("Site", 8), ("Both", 6), ("Last", 1)].into_iter().enumerate() {
        let mut t = Task::new(i as u32 + 1, name, days(n));
        t.predecessors.extend((i == 1).then(|| Dependency::fs(1)));
        t.calendar_uid = (3..5).contains(&i).then_some(SITE);
        p.tasks.push(t);
    }
    p.resources = vec![Resource { calendar_uid: Some(OWN), ..Resource::work(ANA, "Ana", 25.0) }, Resource::work(BEN, "Ben", 30.0)];
    for (task, who) in [(1, ANA), (2, ANA), (2, BEN), (5, BEN)] {
        people::give(p, task, who, 1.0);
    }
}
fn with_yard() -> Vec<u8> {
    written("cal-yard", &file("opx-empty"), yard)
}
fn of<'a>(p: &'a mut Project, name: &str) -> &'a mut Calendar {
    p.calendars.iter_mut().find(|c| c.name == name).unwrap()
}
fn who(p: &mut Project, name: &str) -> usize {
    p.resources.iter().position(|r| r.name == name).unwrap()
}

/// Every way to change the days of a base calendar, one after the other, each on the same file and also on top of one another.
#[test]
fn the_days_of_a_calendar_are_written() {
    let first = with_yard();
    let changes: Vec<(&str, OnPlan)> = vec![
        ("hours", &|p| of(p, "Site").week[1] = Some(hours(&[(480, 720), (750, 1020)]))),
        ("five-shifts", &|p| of(p, "Site").week[2] = Some(hours(&[(60, 120), (180, 240), (300, 360), (480, 720), (780, 1440)]))),
        ("odd-minutes", &|p| of(p, "Site").week[2] = Some(hours(&[(481, 722), (753, 1021)]))),
        ("day-off", &|p| of(p, "Site").week[0] = Some(vec![])),
        ("sunday", &|p| of(p, "Site").week[6] = Some(hours(&[(540, 780)]))),
        ("round-the-clock", &|p| of(p, "Site").week = std::array::from_fn(|_| Some(hours(&[(0, 1440)])))),
        ("usual-again", &|p| of(p, "Site").week = Calendar::standard(0).week),
        ("standard-hours", &|p| of(p, "Standard").week[0] = Some(hours(&[(480, 720)]))),
        ("holiday", &|p| of(p, "Site").exceptions.push(off("Inventory", "2026-01-12", "2026-01-12"))),
        ("before-it", &|p| of(p, "Site").exceptions.insert(0, off("Late start", "2026-01-05", "2026-01-06"))),
        ("no-name", &|p| of(p, "Site").exceptions.push(off("", "2026-02-02", "2026-02-03"))),
        ("long-name", &|p| of(p, "Site").exceptions.push(off(&"A very long name ".repeat(8)[..127], "2026-02-02", "2026-02-03"))),
        ("long-names", &|p| {
            for (i, n) in [60, 64, 65, 100, 126, 127, 127].into_iter().enumerate() {
                let date = format!("2026-06-{:02}", 1 + i);
                of(p, "Site").exceptions.push(off(&format!("{n:03}").repeat(70)[..n], &date, &date));
            }
        }),
        ("long-week-names", &|p| {
            for (i, n) in [64, 100, 126, 127].into_iter().enumerate() {
                let (from, to) = (format!("2026-06-{:02}", 1 + i), format!("2026-06-{:02}", 1 + i));
                of(p, "Site").work_weeks.push(week(&format!("{n:03}").repeat(70)[..n], &from, &to, &[(0, hours(&[(480, 720)]))]));
            }
        }),
        ("odd-name", &|p| of(p, "Site").exceptions.push(off("<Fête> & \"混凝土\" 😀, [x]; 1|2", "2026-01-12", "2026-01-12"))),
        ("open-saturday", &|p| {
            let open = CalendarException { shifts: hours(&[(600, 840), (900, 960)]), ..off("Open", "2026-01-10", "2026-01-10") };
            of(p, "Site").exceptions.push(open);
        }),
        ("moved-holiday", &|p| {
            let x = &mut of(p, "Site").exceptions[0];
            (x.name, x.from, x.to) = ("Holidays".into(), day("2026-01-13"), day("2026-01-16"));
        }),
        ("no-holiday", &|p| of(p, "Site").exceptions.clear()),
        ("yearly", &|p| {
            of(p, "Site").exceptions.push(repeats(off("Founding day", "2026-01-08", "2030-12-31"), Recurrence::Yearly));
        }),
        ("weekly", &|p| {
            let days = Recurrence::Weekly { days: vec![0, 2] };
            of(p, "Site").exceptions.push(repeats(off("Two days", "2026-01-05", "2026-02-27"), days));
        }),
        ("one-in-weekly", &|p| {
            let days = Recurrence::Weekly { days: vec![2] };
            let open = CalendarException { shifts: hours(&[(480, 720)]), ..off("Not this one", "2026-01-07", "2026-01-07") };
            of(p, "Site").exceptions.extend([repeats(off("Wednesdays", "2026-01-05", "2026-02-27"), days), open]);
        }),
        ("very-long", &|p| of(p, "Site").exceptions.push(off("Closed for years", "2027-01-01", "2031-12-31"))),
        ("weekly-for-ever", &|p| {
            let days = Recurrence::Weekly { days: vec![1, 3] };
            of(p, "Site").exceptions.push(repeats(off("Half the week", "2027-01-04", "2048-12-31"), days));
        }),
        ("many", &|p| {
            let from = day("2026-02-02");
            let one = |n: u64| from.checked_add_days(chrono::Days::new(3 * n)).unwrap();
            let all = (0..1500).map(|n| CalendarException::holiday(&format!("Day {n}"), one(n), one(n)));
            of(p, "Site").exceptions.extend(all);
        }),
        ("far-away", &|p| {
            let x = [off("Early", "1984-01-02", "1984-01-03"), off("Late", "2149-01-01", "2149-06-01")];
            of(p, "Site").exceptions.extend(x);
        }),
        ("work-week", &|p| {
            let days = [(0, hours(&[(480, 720)])), (1, vec![]), (5, hours(&[(480, 720)]))];
            of(p, "Site").work_weeks.push(week("Rush", "2026-01-05", "2026-01-11", &days));
        }),
        ("empty-week", &|p| of(p, "Site").work_weeks.push(week("", "2026-01-05", "2026-01-11", &[]))),
        ("other-week", &|p| {
            let w = &mut of(p, "Site").work_weeks[0];
            (w.from, w.to, w.week[1]) = (day("2026-01-12"), day("2026-01-23"), Some(hours(&[(600, 960)])));
        }),
        ("no-weeks", &|p| of(p, "Site").work_weeks.clear()),
        ("standard-holiday", &|p| of(p, "Standard").exceptions.push(off("Closed", "2026-01-06", "2026-01-06"))),
        ("standard-week", &|p| {
            of(p, "Standard").work_weeks.push(week("Short", "2026-01-05", "2026-01-16", &[(4, hours(&[(480, 600)])), (0, vec![])]));
        }),
        ("nothing-left", &|p| {
            let site = of(p, "Site");
            *site = Calendar { uid: site.uid, name: "Site".into(), ..Calendar::standard(0) };
        }),
    ];
    for (name, change) in &changes {
        written(&format!("cal-{name}"), &first, change);
    }
    // One after the other: those that do not come at the same time as another.
    let mut all = first;
    for (name, change) in &changes {
        if ["hours", "holiday", "open-saturday", "yearly", "work-week", "standard-holiday", "standard-week", "no-weeks", "nothing-left"].contains(name) {
            all = written(&format!("cal-then-{name}"), &all, change);
        }
    }
}

#[test]
fn calendars_come_and_go() {
    let first = with_yard();
    let new = |p: &mut Project, name: &str, from: &str| {
        let uid = p.alloc_uid();
        let c = Calendar { uid, name: name.into(), ..of(p, from).clone() };
        p.calendars.push(c);
        uid
    };
    written("cal-new", &first, |p| {
        let uid = p.alloc_uid();
        p.calendars.push(Calendar { name: "Crew".into(), ..Calendar::standard(uid) });
    });
    let copied = written("cal-copied", &first, |p| {
        let uid = new(p, "Copy of Site", "Site");
        p.tasks[2].calendar_uid = Some(uid);
    });
    written("cal-copy-gone", &copied, |p| {
        let uid = of(p, "Copy of Site").uid;
        p.tasks[2].calendar_uid = None;
        p.calendars.retain(|c| c.uid != uid);
    });
    written("cal-original-gone", &copied, |p| {
        let (old, copy) = (of(p, "Site").uid, of(p, "Copy of Site").uid);
        p.tasks.iter_mut().filter(|t| t.calendar_uid == Some(old)).for_each(|t| t.calendar_uid = Some(copy));
        p.calendars.retain(|c| c.uid != old);
        of(p, "Copy of Site").name = "Site".into();
    });
    for (i, c) in [Calendar::twenty_four_hours(0), Calendar::night_shift(0)].into_iter().enumerate() {
        written(&format!("cal-stock-{i}"), &first, |p| {
            let uid = p.alloc_uid();
            p.calendars.push(Calendar { uid, ..c.clone() });
            p.tasks[2].calendar_uid = Some(uid);
            p.tasks[5].calendar_uid = Some(uid);
        });
    }
    written("cal-renamed", &first, |p| of(p, "Site").name = "The yard, and \"all\" [of it]; | 混凝土".into());
    written("cal-name-of-51", &first, |p| of(p, "Site").name = "n".repeat(51));
    written("cal-standard-renamed", &first, |p| of(p, "Standard").name = "Our usual days".into());
    written("cal-gone", &first, |p| {
        p.tasks.iter_mut().for_each(|t| t.calendar_uid = None);
        p.calendars.retain(|c| c.name != "Site");
    });
    // That of the plan.
    let site = written("cal-of-the-plan", &first, |p| p.properties.calendar_uid = of(p, "Site").uid);
    written("cal-of-the-plan-renamed", &site, |p| of(p, "Site").name = "Building site in the north".into());
    written("cal-of-the-plan-back", &site, |p| p.properties.calendar_uid = of(p, "Standard").uid);
    written("cal-of-the-plan-new", &first, |p| p.properties.calendar_uid = new(p, "X", "Site"));
    // Without the usual one, on which the calendars of the people were built.
    written("cal-without-standard", &site, |p| {
        let (old, site) = (of(p, "Standard").uid, of(p, "Site").uid);
        p.calendars.iter_mut().filter(|c| c.base_uid == Some(old)).for_each(|c| c.base_uid = Some(site));
        p.resources.iter_mut().filter(|r| r.calendar_uid == Some(old)).for_each(|r| r.calendar_uid = Some(site));
        p.calendars.retain(|c| c.uid != old);
    });
    // A number that is that of somebody's own calendar in the file.
    written("cal-taken-number", &first, |p| {
        let taken = p.resources[1].calendar_uid.unwrap();
        p.resources[1].calendar_uid = None;
        p.calendars.retain(|c| c.uid != taken);
        p.calendars.push(Calendar { uid: taken, name: "Takes a number".into(), ..Calendar::standard(0) });
        p.tasks[2].calendar_uid = Some(taken);
    });
}

#[test]
fn people_have_days_of_their_own() {
    let first = with_yard();
    let ana = |p: &mut Project| {
        let uid = p.resources[0].calendar_uid.unwrap();
        p.calendars.iter().position(|c| c.uid == uid).unwrap()
    };
    let own = |p: &mut Project, who: usize, change: &dyn Fn(&mut Calendar)| {
        let uid = p.alloc_uid();
        let base = p.properties.calendar_uid;
        let mut c = Calendar::derived(uid, &p.resources[who].name, base);
        change(&mut c);
        p.calendars.push(c);
        p.resources[who].calendar_uid = Some(uid);
    };
    let away = |c: &mut Calendar| c.exceptions.push(off("Away", "2026-01-12", "2026-01-13"));
    written("own-hours", &first, |p| {
        let i = ana(p);
        p.calendars[i].week[1] = Some(hours(&[(540, 720), (780, 900)]));
    });
    written("own-holiday", &first, |p| {
        let i = ana(p);
        away(&mut p.calendars[i]);
    });
    written("own-week", &first, |p| {
        let i = ana(p);
        p.calendars[i].work_weeks.push(week("Late", "2026-01-12", "2026-01-23", &[(2, hours(&[(600, 1080)]))]));
    });
    written("own-other-base", &first, |p| {
        let (i, site) = (ana(p), of(p, "Site").uid);
        p.calendars[i].base_uid = Some(site);
    });
    let none = written("own-none", &first, |p| p.resources[0].calendar_uid = None);
    written("own-again", &none, |p| own(p, 0, &away));
    written("own-first", &first, |p| own(p, 1, &away));
    written("own-first-hours", &first, |p| own(p, 1, &|c| c.week = std::array::from_fn(|d| Some(if d < 2 { hours(&[(480, 960)]) } else { vec![] }))));
    written("own-swapped", &first, |p| {
        let taken = p.resources[0].calendar_uid;
        p.resources[0].calendar_uid = p.resources[1].calendar_uid;
        p.resources[1].calendar_uid = taken;
    });
    written("own-new-person", &first, |p| {
        let uid = p.alloc_uid();
        p.resources.push(Resource::work(uid, "Cleo", 10.0));
        own(p, 2, &away);
        people::give(p, 3, uid, 1.0);
    });
    written("own-for-two", &first, |p| p.resources[1].calendar_uid = p.resources[0].calendar_uid);
    written("own-becomes-one-for-all", &first, |p| {
        let i = ana(p);
        let c = &mut p.calendars[i];
        (c.base_uid, c.name) = (None, "Four and a half days".into());
        c.week = std::array::from_fn(|d| c.week[d].clone().or_else(|| Calendar::standard(0).week[d].clone()));
        p.tasks[2].calendar_uid = Some(c.uid);
    });
    // The one that everybody builds on changes, and so do the days of those who say nothing else.
    written("own-stays", &first, |p| {
        let c = of(p, "Standard");
        c.exceptions.push(off("Closed", "2026-01-09", "2026-01-12"));
        c.work_weeks.push(week("Short", "2026-01-05", "2026-01-23", &[(4, vec![]), (1, hours(&[(480, 600)]))]));
    });
}

/// Repeating exceptions of the kinds that the plan here has as single days stay what they were in the file, until one of those
/// days is changed.
#[test]
fn what_repeats_in_other_ways_stays() {
    let original = file("opx-repeating");
    let raw = |bytes: &[u8]| -> usize {
        let notes = mpp::from_mpp(bytes).unwrap().notes;
        notes.iter().filter(|n| n.contains("repeats in a way")).count()
    };
    assert_eq!(raw(&original), 4);
    let more = written("cal-repeat-more", &original, |p| of(p, "Repeats").exceptions.push(off("One more", "2026-02-02", "2026-02-02")));
    assert_eq!(raw(&more), 4, "all of them are still what they were");
    let less = written("cal-repeat-less", &original, |p| {
        let c = of(p, "Repeats");
        let i = c.exceptions.iter().position(|x| x.name == "The tenth").unwrap();
        c.exceptions.remove(i);
    });
    assert_eq!(raw(&less), 3, "one of them became days");
    let ranked = file("opx-which-exception");
    written("cal-which-more", &ranked, |p| of(p, "Mixed").exceptions.push(off("One more", "2026-01-15", "2026-01-15")));
    // On that Wednesday another one counts now.
    written("cal-which-less", &ranked, |p| of(p, "Mixed").exceptions.retain(|x| x.name != "Long Wednesday"));
    written("cal-which-none", &ranked, |p| of(p, "Mixed").exceptions.retain(|x| x.name != "Wednesdays"));
    let people = file("opx-days-of-people");
    written("cal-people-week", &people, |p| of(p, "Standard").work_weeks[0].week[1] = Some(hours(&[(480, 660)])));
    written("cal-people-no-week", &people, |p| of(p, "Standard").work_weeks.clear());
    written("cal-people-open", &people, |p| of(p, "Standard").exceptions.clear());
    written("cal-people-same", &people, |p| {
        let (ana, dan) = (who(p, "Ana"), who(p, "Dan"));
        p.resources[dan].calendar_uid = p.resources[ana].calendar_uid;
    });
}

#[test]
fn calendars_that_a_file_has_no_form_for_are_refused() {
    let first = with_yard();
    let refused = |words: &str, change: &dyn Fn(&mut Project)| {
        let mut after = plan(&first);
        change(&mut after);
        match proven(&first, &after, now()) {
            Err(SaveError::Write(WriteError::NotYet(what))) => assert!(what.contains(words), "{what}"),
            other => panic!("{words}: {:?}", other.map(|b| b.0.len())),
        }
    };
    let add = |x: CalendarException| move |p: &mut Project| of(p, "Site").exceptions.push(x.clone());
    refused("more than 5 shifts", &|p| of(p, "Site").week[0] = Some((0..6).map(|n| Shift::hours(2 * n, 2 * n + 1)).collect()));
    refused("on the same day ('Holiday' and 'Again')", &add(off("Again", "2026-01-15", "2026-01-20")));
    refused("which falls on no day", &add(repeats(off("Never", "2026-01-05", "2026-01-06"), Recurrence::Weekly { days: vec![4] })));
    refused("29 February", &add(repeats(off("Leap", "2028-02-29", "2040-12-31"), Recurrence::Yearly)));
    refused("before 1984", &add(off("Long ago", "1970-01-01", "1970-01-01")));
    refused("after 2149", &add(off("For ever", "2026-05-01", "9999-12-31")));
    refused("its long name", &add(off(&"n".repeat(128), "2026-05-01", "2026-05-01")));
    refused("at the same time as 'Winter'", &|p| of(p, "Site").work_weeks.push(week("Too", "2026-01-30", "2026-02-10", &[])));
    refused("two calendars with the name", &|p| of(p, "Site").name = "standard".into());
    refused("the name of the calendar", &|p| of(p, "Site").name = "n".repeat(52));
    refused("builds on another one", &|p| p.tasks[0].calendar_uid = p.resources[0].calendar_uid);
    refused("as the calendar of the plan", &|p| p.properties.calendar_uid = p.resources[0].calendar_uid.unwrap());
    let derived = |p: &mut Project| {
        let uid = p.alloc_uid();
        let mut c = Calendar::derived(uid, "Crew", 1);
        c.week[0] = Some(vec![]);
        p.calendars.push(c);
        uid
    };
    refused("which builds on 'Crew'", &|p| {
        let uid = derived(p);
        let own = p.resources[0].calendar_uid.unwrap();
        p.calendars.iter_mut().find(|c| c.uid == own).unwrap().base_uid = Some(uid);
    });
    // A name that is lost is said.
    let mut after = plan(&first);
    let uid = derived(&mut after);
    after.resources.iter_mut().for_each(|r| r.calendar_uid = Some(uid));
    let notes = proven(&first, &after, now()).unwrap().1;
    assert_eq!(notes, ["An .mpp file has no name for the calendar 'Crew': it is kept as the working time of 'Ana' and 'Ben', a copy for each."]);
    let mut after = plan(&first);
    derived(&mut after);
    let notes = proven(&first, &after, now()).unwrap().1;
    assert_eq!(notes, ["The calendar 'Crew' is not kept in an .mpp file: it builds on another one, and nobody works by it."]);
    // The days of somebody who is gone are no loss, also when the plan is saved once more.
    let mut after = plan(&first);
    after.resources.remove(0);
    after.drop_dangling();
    let (bytes, notes) = proven(&first, &after, now()).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    after.tasks[0].name = "Another name".into();
    proven(&bytes, &after, now()).unwrap();
}
