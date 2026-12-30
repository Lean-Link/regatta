//! The numbers Microsoft Project XML uses for custom fields.
//!
//! They are the values of the `pjTask...` and `pjResource...` constants in Microsoft's published
//! PjField list. The numbers run in stretches, so each kind is written as its stretches.
//!
//! All 240 were checked on 2026-12-22: Microsoft Project read a file with a value under each
//! number and saved it again with the same field name beside each number.

use core_model::{FieldKey, FieldKind, FieldOwner};

/// `(first field number, its id, how many fields, step between ids)`
type Run = (u8, u32, u8, u32);

fn runs(owner: FieldOwner, kind: FieldKind) -> &'static [Run] {
    use FieldKind::*;
    match (owner, kind) {
        (FieldOwner::Task, Text) => &[(1, 188_743_731, 5, 3), (6, 188_743_746, 5, 1), (11, 188_743_997, 20, 1)],
        (FieldOwner::Task, Number) => &[(1, 188_743_767, 5, 1), (6, 188_743_982, 15, 1)],
        (FieldOwner::Task, Cost) => &[(1, 188_743_786, 3, 1), (4, 188_743_938, 7, 1)],
        (FieldOwner::Task, Date) => &[(1, 188_743_945, 10, 1)],
        (FieldOwner::Task, Flag) => &[(1, 188_743_752, 10, 1), (11, 188_743_972, 10, 1)],
        (FieldOwner::Task, Duration) => &[(1, 188_743_783, 3, 1), (4, 188_743_955, 7, 1)],
        // The first five sit beside their text field; the rest alternate start and finish.
        (FieldOwner::Task, Start) => &[(1, 188_743_732, 5, 3), (6, 188_743_962, 5, 2)],
        (FieldOwner::Task, Finish) => &[(1, 188_743_733, 5, 3), (6, 188_743_963, 5, 2)],
        (FieldOwner::Resource, Text) => {
            &[(1, 205_520_904, 2, 1), (3, 205_520_926, 3, 1), (6, 205_520_993, 5, 1), (11, 205_521_121, 20, 1)]
        }
        (FieldOwner::Resource, Number) => &[(1, 205_521_008, 5, 1), (6, 205_521_101, 15, 1)],
        (FieldOwner::Resource, Cost) => &[(1, 205_521_019, 3, 1), (4, 205_521_062, 7, 1)],
        (FieldOwner::Resource, Date) => &[(1, 205_521_069, 10, 1)],
        // Flag10 comes before Flag1 in the published list.
        (FieldOwner::Resource, Flag) => &[(1, 205_521_023, 9, 1), (10, 205_521_022, 1, 1), (11, 205_521_091, 10, 1)],
        (FieldOwner::Resource, Duration) => &[(1, 205_521_013, 3, 1), (4, 205_521_079, 7, 1)],
        (FieldOwner::Resource, Start) => &[(1, 205_520_998, 5, 1), (6, 205_521_116, 5, 1)],
        (FieldOwner::Resource, Finish) => &[(1, 205_521_003, 5, 1), (6, 205_521_086, 5, 1)],
    }
}

/// The file's number for a field.
pub fn id(owner: FieldOwner, key: FieldKey) -> u32 {
    runs(owner, key.kind)
        .iter()
        .find(|(first, _, count, _)| (*first..first + count).contains(&key.number))
        .map_or(0, |(first, id, _, step)| id + u32::from(key.number - first) * step)
}

/// The field a number in the file stands for.
pub fn of(number: u32) -> Option<(FieldOwner, FieldKey)> {
    [FieldOwner::Task, FieldOwner::Resource]
        .into_iter()
        .flat_map(|owner| FieldKey::all().map(move |key| (owner, key)))
        .find(|(owner, key)| id(*owner, *key) == number)
}

/// The numbers under which Microsoft Project writes its own fields in a formula, `[MSPJ188743694]`,
/// with the names they have here. Read from files it saved on 2026-12-23. It writes Start, Finish,
/// Duration and the baseline's three under the second number and reads both.
const TASK_BUILT_IN: [(u32, &str); 57] = [
    (188743694, "Name"), (188743715, "Start"), (188744965, "Start"), (188743716, "Finish"), (188744966, "Finish"),
    (188743709, "Duration"), (188744967, "Duration"), (188743717, "Early Start"), (188743718, "Early Finish"),
    (188743719, "Late Start"), (188743720, "Late Finish"), (188743721, "Actual Start"), (188743722, "Actual Finish"),
    (188743698, "Constraint Date"), (188744117, "Deadline"), (37748835, "Current Date"), (37748805, "Status Date"),
    (188743712, "% Complete"), (188743713, "% Work Complete"), (188743704, "Milestone"), (188743699, "Critical"),
    (188743772, "Summary"), (188743905, "Overallocated"), (188744959, "Active"), (188743680, "Work"),
    (188743681, "Baseline Work"), (188743682, "Actual Work"), (188743683, "Work Variance"), (188743684, "Remaining Work"),
    (188743685, "Cost"), (188743686, "Baseline Cost"), (188743687, "Actual Cost"), (188743688, "Fixed Cost"),
    (188743689, "Cost Variance"), (188743690, "Remaining Cost"), (188743774, "Notes"), (188743702, "Total Slack"),
    (188743701, "Free Slack"), (188743723, "Baseline Start"), (188744979, "Baseline Start"), (188743724, "Baseline Finish"),
    (188744980, "Baseline Finish"), (188743707, "Baseline Duration"), (188744981, "Baseline Duration"),
    (188743711, "Remaining Duration"), (188743708, "Actual Duration"), (188743710, "Duration Variance"),
    (188743725, "Start Variance"), (188743726, "Finish Variance"), (188743705, "Priority"), (188743700, "Leveling Delay"),
    (188743729, "Resource Names"), (188743782, "Outline Number"), (188743696, "WBS"), (188743703, "ID"),
    (188743766, "Unique ID"), (188743765, "Outline Level"),
];
const RESOURCE_BUILT_IN: [(u32, &str); 17] = [
    (205520897, "Name"), (205520898, "Initials"), (205520899, "Group"), (205520906, "Code"), (205521196, "Type"),
    (205520931, "Email Address"), (205521195, "Material Label"), (205520896, "ID"), (205520923, "Unique ID"),
    (205520924, "Notes"), (205520900, "Max Units"), (205520909, "Work"), (205520902, "Standard Rate"),
    (205520903, "Overtime Rate"), (205520914, "Cost Per Use"), (205520908, "Cost"), (37748835, "Current Date"),
];

/// The name of one of Microsoft Project's own fields, by the number it writes in a formula.
pub fn built_in(owner: FieldOwner, number: u32) -> Option<&'static str> {
    table(owner).iter().find(|(n, _)| *n == number).map(|(_, name)| *name)
}

/// The other way round: the number that Microsoft Project writes for one of its own fields.
pub fn number(owner: FieldOwner, name: &str) -> Option<u32> {
    table(owner).iter().rev().find(|(_, n)| *n == name).map(|(number, _)| *number)
}

fn table(owner: FieldOwner) -> &'static [(u32, &'static str)] {
    match owner {
        FieldOwner::Task => &TASK_BUILT_IN,
        FieldOwner::Resource => &RESOURCE_BUILT_IN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn task(key: &str) -> u32 {
        id(FieldOwner::Task, key.parse().unwrap())
    }
    fn resource(key: &str) -> u32 {
        id(FieldOwner::Resource, key.parse().unwrap())
    }

    #[test]
    fn every_field_has_a_number_of_its_own() {
        let all: HashSet<u32> = [FieldOwner::Task, FieldOwner::Resource]
            .into_iter()
            .flat_map(|o| FieldKey::all().map(move |k| id(o, k)))
            .collect();
        assert_eq!(all.len(), 240);
        assert!(!all.contains(&0));
        for key in FieldKey::all() {
            assert_eq!(of(id(FieldOwner::Task, key)), Some((FieldOwner::Task, key)));
            assert_eq!(of(id(FieldOwner::Resource, key)), Some((FieldOwner::Resource, key)));
        }
        assert_eq!(of(188_744_339), None);
    }

    /// Microsoft Project adds a value of its own to tasks and to resources, under numbers that are
    /// not custom fields and that its files do not describe.
    #[test]
    fn numbers_of_microsoft_projects_own_are_not_fields() {
        assert_eq!((of(188_744_339), of(205_521_403)), (None, None));
    }

    /// Every field with the number Microsoft Project saved beside its name on 2026-12-22, read
    /// from a file in which each of the 240 fields held a value.
    const SAVED: &str = "
        task: text1 188743731, text2 188743734, text3 188743737, text4 188743740, text5 188743743,
          text6 188743746, text7 188743747, text8 188743748, text9 188743749, text10 188743750,
          text11 188743997, text12 188743998, text13 188743999, text14 188744000, text15 188744001,
          text16 188744002, text17 188744003, text18 188744004, text19 188744005, text20 188744006,
          text21 188744007, text22 188744008, text23 188744009, text24 188744010, text25 188744011,
          text26 188744012, text27 188744013, text28 188744014, text29 188744015, text30 188744016
        task: number1 188743767, number2 188743768, number3 188743769, number4 188743770,
          number5 188743771, number6 188743982, number7 188743983, number8 188743984, number9 188743985,
          number10 188743986, number11 188743987, number12 188743988, number13 188743989,
          number14 188743990, number15 188743991, number16 188743992, number17 188743993,
          number18 188743994, number19 188743995, number20 188743996
        task: cost1 188743786, cost2 188743787, cost3 188743788, cost4 188743938, cost5 188743939,
          cost6 188743940, cost7 188743941, cost8 188743942, cost9 188743943, cost10 188743944
        task: date1 188743945, date2 188743946, date3 188743947, date4 188743948, date5 188743949,
          date6 188743950, date7 188743951, date8 188743952, date9 188743953, date10 188743954
        task: flag1 188743752, flag2 188743753, flag3 188743754, flag4 188743755, flag5 188743756,
          flag6 188743757, flag7 188743758, flag8 188743759, flag9 188743760, flag10 188743761,
          flag11 188743972, flag12 188743973, flag13 188743974, flag14 188743975, flag15 188743976,
          flag16 188743977, flag17 188743978, flag18 188743979, flag19 188743980, flag20 188743981
        task: duration1 188743783, duration2 188743784, duration3 188743785, duration4 188743955,
          duration5 188743956, duration6 188743957, duration7 188743958, duration8 188743959,
          duration9 188743960, duration10 188743961
        task: start1 188743732, start2 188743735, start3 188743738, start4 188743741, start5 188743744,
          start6 188743962, start7 188743964, start8 188743966, start9 188743968, start10 188743970
        task: finish1 188743733, finish2 188743736, finish3 188743739, finish4 188743742,
          finish5 188743745, finish6 188743963, finish7 188743965, finish8 188743967, finish9 188743969,
          finish10 188743971
        resource: text1 205520904, text2 205520905, text3 205520926, text4 205520927, text5 205520928,
          text6 205520993, text7 205520994, text8 205520995, text9 205520996, text10 205520997,
          text11 205521121, text12 205521122, text13 205521123, text14 205521124, text15 205521125,
          text16 205521126, text17 205521127, text18 205521128, text19 205521129, text20 205521130,
          text21 205521131, text22 205521132, text23 205521133, text24 205521134, text25 205521135,
          text26 205521136, text27 205521137, text28 205521138, text29 205521139, text30 205521140
        resource: number1 205521008, number2 205521009, number3 205521010, number4 205521011,
          number5 205521012, number6 205521101, number7 205521102, number8 205521103, number9 205521104,
          number10 205521105, number11 205521106, number12 205521107, number13 205521108,
          number14 205521109, number15 205521110, number16 205521111, number17 205521112,
          number18 205521113, number19 205521114, number20 205521115
        resource: cost1 205521019, cost2 205521020, cost3 205521021, cost4 205521062, cost5 205521063,
          cost6 205521064, cost7 205521065, cost8 205521066, cost9 205521067, cost10 205521068
        resource: date1 205521069, date2 205521070, date3 205521071, date4 205521072, date5 205521073,
          date6 205521074, date7 205521075, date8 205521076, date9 205521077, date10 205521078
        resource: flag1 205521023, flag2 205521024, flag3 205521025, flag4 205521026, flag5 205521027,
          flag6 205521028, flag7 205521029, flag8 205521030, flag9 205521031, flag10 205521022,
          flag11 205521091, flag12 205521092, flag13 205521093, flag14 205521094, flag15 205521095,
          flag16 205521096, flag17 205521097, flag18 205521098, flag19 205521099, flag20 205521100
        resource: duration1 205521013, duration2 205521014, duration3 205521015, duration4 205521079,
          duration5 205521080, duration6 205521081, duration7 205521082, duration8 205521083,
          duration9 205521084, duration10 205521085
        resource: start1 205520998, start2 205520999, start3 205521000, start4 205521001,
          start5 205521002, start6 205521116, start7 205521117, start8 205521118, start9 205521119,
          start10 205521120
        resource: finish1 205521003, finish2 205521004, finish3 205521005, finish4 205521006,
          finish5 205521007, finish6 205521086, finish7 205521087, finish8 205521088, finish9 205521089,
          finish10 205521090
";

    #[test]
    fn every_number_is_the_one_microsoft_project_saves() {
        let (mut owner, mut seen) = (FieldOwner::Task, 0);
        for line in SAVED.lines() {
            let fields = match line.split_once(':') {
                Some((who, rest)) => {
                    owner = if who.trim() == "task" { FieldOwner::Task } else { FieldOwner::Resource };
                    rest
                }
                None => line,
            };
            for pair in fields.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                let (key, number) = pair.split_once(' ').unwrap();
                let (key, number): (FieldKey, u32) = (key.parse().unwrap(), number.parse().unwrap());
                assert_eq!(id(owner, key), number, "{pair}");
                assert_eq!(of(number), Some((owner, key)), "{pair}");
                seen += 1;
            }
        }
        assert_eq!(seen, 240);
    }

    /// Numbers Microsoft Project itself gave back with the field's name on 2026-12-22.
    #[test]
    fn numbers_seen_in_files_from_microsoft_project() {
        assert_eq!(
            [task("text1"), task("text2"), task("text5"), task("number1"), task("flag1"), task("date1"), task("duration1")],
            [188_743_731, 188_743_734, 188_743_743, 188_743_767, 188_743_752, 188_743_945, 188_743_783]
        );
        assert_eq!(resource("text1"), 205_520_904);
    }

    /// The ends of each stretch, from the published list.
    #[test]
    fn numbers_from_the_published_list() {
        assert_eq!([task("text6"), task("text10"), task("text11"), task("text30")], [188_743_746, 188_743_750, 188_743_997, 188_744_016]);
        assert_eq!([task("number5"), task("number6"), task("number20")], [188_743_771, 188_743_982, 188_743_996]);
        assert_eq!([task("cost1"), task("cost3"), task("cost4"), task("cost10")], [188_743_786, 188_743_788, 188_743_938, 188_743_944]);
        assert_eq!([task("flag10"), task("flag11"), task("flag20"), task("date10")], [188_743_761, 188_743_972, 188_743_981, 188_743_954]);
        assert_eq!([task("duration3"), task("duration4"), task("duration10")], [188_743_785, 188_743_955, 188_743_961]);
        assert_eq!([task("start1"), task("finish1"), task("start5"), task("finish5")], [188_743_732, 188_743_733, 188_743_744, 188_743_745]);
        assert_eq!([task("start6"), task("finish6"), task("start10"), task("finish10")], [188_743_962, 188_743_963, 188_743_970, 188_743_971]);
        assert_eq!([resource("text2"), resource("text3"), resource("text5"), resource("text6"), resource("text10")], [205_520_905, 205_520_926, 205_520_928, 205_520_993, 205_520_997]);
        assert_eq!([resource("text11"), resource("text30"), resource("number1"), resource("number5")], [205_521_121, 205_521_140, 205_521_008, 205_521_012]);
        assert_eq!([resource("number6"), resource("number20"), resource("cost1"), resource("cost3")], [205_521_101, 205_521_115, 205_521_019, 205_521_021]);
        assert_eq!([resource("cost4"), resource("cost10"), resource("date1"), resource("date10")], [205_521_062, 205_521_068, 205_521_069, 205_521_078]);
        assert_eq!([resource("flag1"), resource("flag9"), resource("flag10"), resource("flag11"), resource("flag20")], [205_521_023, 205_521_031, 205_521_022, 205_521_091, 205_521_100]);
        assert_eq!([resource("duration1"), resource("duration3"), resource("duration4"), resource("duration10")], [205_521_013, 205_521_015, 205_521_079, 205_521_085]);
        assert_eq!([resource("start1"), resource("start5"), resource("start6"), resource("start10")], [205_520_998, 205_521_002, 205_521_116, 205_521_120]);
        assert_eq!([resource("finish1"), resource("finish5"), resource("finish6"), resource("finish10")], [205_521_003, 205_521_007, 205_521_086, 205_521_090]);
    }
}
