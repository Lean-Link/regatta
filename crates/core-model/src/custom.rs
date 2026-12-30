//! Custom fields: spare columns a plan can use for its own data, such as `Text1` or `Flag3`.
//!
//! Tasks and resources each have the same set. A value lives on its task or resource under the
//! field's key; a field can be given a name of its own, kept with the project's properties.

use crate::duration::Duration;
use crate::project::ModelError;
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldKind {
    Text,
    Number,
    Cost,
    Date,
    Flag,
    Duration,
    Start,
    Finish,
}

impl FieldKind {
    pub const ALL: [Self; 8] = [
        Self::Text,
        Self::Number,
        Self::Cost,
        Self::Date,
        Self::Flag,
        Self::Duration,
        Self::Start,
        Self::Finish,
    ];

    /// How many fields of this kind there are, numbered from 1.
    pub fn count(self) -> u8 {
        match self {
            Self::Text => 30,
            Self::Number | Self::Flag => 20,
            _ => 10,
        }
    }

    /// `Text`, as in `Text1`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Number => "Number",
            Self::Cost => "Cost",
            Self::Date => "Date",
            Self::Flag => "Flag",
            Self::Duration => "Duration",
            Self::Start => "Start",
            Self::Finish => "Finish",
        }
    }
}

/// One custom field, written `text1` in files and commands and `Text1` on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FieldKey {
    pub kind: FieldKind,
    /// From 1 to the kind's count.
    pub number: u8,
}

impl FieldKey {
    pub fn new(kind: FieldKind, number: u8) -> Option<Self> {
        (1..=kind.count()).contains(&number).then_some(Self { kind, number })
    }

    /// Every field, kind by kind.
    pub fn all() -> impl Iterator<Item = Self> {
        FieldKind::ALL.into_iter().flat_map(|kind| (1..=kind.count()).map(move |number| Self { kind, number }))
    }

    /// `Text1`.
    pub fn label(self) -> String {
        format!("{}{}", self.kind.label(), self.number)
    }
}

impl fmt::Display for FieldKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.kind.label().to_lowercase(), self.number)
    }
}

impl FromStr for FieldKey {
    type Err = ModelError;
    /// Reads `text1` or `Text1`.
    fn from_str(s: &str) -> Result<Self, ModelError> {
        let digits = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
        let (name, number) = s.split_at(digits);
        FieldKind::ALL
            .into_iter()
            .find(|k| k.label().eq_ignore_ascii_case(name))
            .zip(number.parse::<u8>().ok().filter(|_| !number.starts_with('0')))
            .and_then(|(kind, number)| Self::new(kind, number))
            .ok_or_else(|| ModelError::Invalid(format!("'{s}' is not a custom field")))
    }
}

impl TryFrom<String> for FieldKey {
    type Error = ModelError;
    fn try_from(s: String) -> Result<Self, ModelError> {
        s.parse()
    }
}

impl From<FieldKey> for String {
    fn from(key: FieldKey) -> String {
        key.to_string()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CustomValue {
    Text(String),
    /// Also an amount of money for a cost field.
    Number(f64),
    Date(NaiveDateTime),
    Flag(bool),
    Duration(Duration),
}

impl CustomValue {
    pub fn fits(&self, kind: FieldKind) -> bool {
        matches!(
            (self, kind),
            (Self::Text(_), FieldKind::Text)
                | (Self::Number(_), FieldKind::Number | FieldKind::Cost)
                | (Self::Date(_), FieldKind::Date | FieldKind::Start | FieldKind::Finish)
                | (Self::Flag(_), FieldKind::Flag)
                | (Self::Duration(_), FieldKind::Duration)
        )
    }

    /// What a field shows when nothing was ever put in it: no text, zero, no.
    pub fn is_blank(&self) -> bool {
        match self {
            Self::Text(t) => t.is_empty(),
            Self::Number(n) => *n == 0.0,
            Self::Date(_) => false,
            Self::Flag(on) => !on,
            Self::Duration(d) => d.minutes == 0,
        }
    }
}

/// The custom values of one task or resource. Blank values are left out.
pub type CustomValues = BTreeMap<FieldKey, CustomValue>;

/// Puts a value in, or takes the field out when there is none or it is blank.
pub fn put(values: &mut CustomValues, key: FieldKey, value: Option<CustomValue>) {
    match value.filter(|v| !v.is_blank()) {
        Some(v) => values.insert(key, v),
        None => values.remove(&key),
    };
}

/// A value that does not belong in its field, if there is one.
pub(crate) fn misfit(values: &CustomValues) -> Option<FieldKey> {
    values
        .iter()
        .find(|(k, v)| !v.fits(k.kind) || FieldKey::new(k.kind, k.number).is_none() || !sound(v))
        .map(|(k, _)| *k)
}

fn sound(value: &CustomValue) -> bool {
    match value {
        CustomValue::Number(n) => n.is_finite(),
        // A formula may give a duration below zero, as slack can be; one typed in may not.
        CustomValue::Duration(d) => d.minutes.abs() < 1_000_000_000_000,
        _ => true,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldOwner {
    Task,
    Resource,
}

/// How a summary task gets its value of a field from the tasks under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Rollup {
    /// The largest value, the latest date; for a flag, Yes when any task says Yes.
    Maximum,
    /// The smallest value, the earliest date; for a flag, Yes when every task says Yes.
    Minimum,
    /// How many tasks are under it, summary tasks included.
    CountAll,
    Sum,
    /// The average of the tasks under it that are not summary tasks.
    Average,
    /// The average of the tasks one level under it.
    AverageFirst,
    /// How many tasks are one level under it.
    CountFirst,
    /// How many tasks under it are not summary tasks.
    CountLeaves,
}

impl Rollup {
    pub const ALL: [Self; 8] = [
        Self::Maximum, Self::Minimum, Self::CountAll, Self::Sum, Self::Average, Self::AverageFirst, Self::CountFirst, Self::CountLeaves,
    ];

    /// Whether a field of this kind can be rolled up this way: numbers and costs in every way,
    /// durations without counting, dates and flags by the largest or smallest, texts not at all.
    pub fn fits(self, kind: FieldKind) -> bool {
        match kind {
            FieldKind::Text => false,
            FieldKind::Number | FieldKind::Cost => true,
            FieldKind::Duration => !matches!(self, Self::CountAll | Self::CountFirst | Self::CountLeaves),
            FieldKind::Date | FieldKind::Start | FieldKind::Finish | FieldKind::Flag => matches!(self, Self::Maximum | Self::Minimum),
        }
    }

    /// The number Microsoft Project's XML has for it (`RollupType`).
    pub fn code(self) -> u32 {
        Self::ALL.iter().position(|r| *r == self).unwrap_or(0) as u32
    }

    pub fn from_code(code: u32) -> Option<Self> {
        Self::ALL.get(code as usize).copied()
    }
}

/// What a graphical indicator tests a field's value for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum IndicatorTest {
    Equals,
    NotEquals,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    /// Between two values, both included.
    Within,
    NotWithin,
    Contains,
    NotContains,
    ContainsExactly,
    /// Holds for every value: the rule for whatever the rules before it left.
    Any,
}

impl IndicatorTest {
    /// How many values the test is given.
    pub fn takes(self) -> usize {
        match self {
            Self::Any => 0,
            Self::Within | Self::NotWithin => 2,
            _ => 1,
        }
    }

    /// A test of what a text contains, which only a text field can be put to.
    pub fn of_text(self) -> bool {
        matches!(self, Self::Contains | Self::NotContains | Self::ContainsExactly)
    }
}

/// The pictures an indicator can show: a shape and its colour. They are the program's own.
pub const INDICATOR_IMAGES: [&str; 18] = [
    "circle-green", "circle-yellow", "circle-red", "circle-blue", "circle-grey",
    "square-green", "square-yellow", "square-red", "square-blue", "square-grey",
    "flag-green", "flag-yellow", "flag-red", "flag-blue", "flag-grey",
    "check-green", "cross-red", "warn-yellow",
];

/// One rule of a field's graphical indicators: the picture shown in place of the value when the
/// test holds. The first rule that holds decides.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Indicator {
    pub test: IndicatorTest,
    /// What the value is tested against: none, one, or two for a range.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<CustomValue>,
    pub image: String,
}

/// What a plan says about one of its custom fields: a name of its own, a formula that works
/// its value out, or a list of the values it may hold. A field has a formula or a list, not both.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomField {
    pub owner: FieldOwner,
    pub key: FieldKey,
    /// Empty when the field keeps the name it has anyway, such as `Text1`.
    #[serde(default)]
    pub name: String,
    /// Works the field's value out for every task or resource; nothing can be typed in then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    /// Summary tasks get the formula's value too. Without this they stay empty.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub summary_formula: bool,
    /// Summary tasks get their value from the tasks under them, in this way. Task fields only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollup: Option<Rollup>,
    /// Graphical indicators: pictures shown in the sheets in place of the value.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub indicators: Vec<Indicator>,
    /// The values to choose from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub list: Vec<ListItem>,
    /// Values that are not in the list may be typed in as well.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub allow_other: bool,
}

/// One value of a field's list, and what it stands for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListItem {
    pub value: CustomValue,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

impl CustomField {
    pub fn named(owner: FieldOwner, key: FieldKey, name: &str) -> Self {
        Self { owner, key, name: name.into(), formula: None, summary_formula: false, rollup: None, indicators: vec![], list: vec![], allow_other: false }
    }

    /// Says nothing the field would not be without it.
    pub fn is_plain(&self) -> bool {
        self.name.is_empty() && self.formula.is_none() && self.list.is_empty() && self.rollup.is_none() && self.indicators.is_empty()
    }

    /// Whether the list lets this value in. Text is compared without regard to capitals.
    pub fn allows(&self, value: &CustomValue) -> bool {
        self.list.is_empty() || self.allow_other || self.list.iter().any(|i| same(&i.value, value))
    }
}

/// Two values that a person would call the same.
pub fn same(a: &CustomValue, b: &CustomValue) -> bool {
    match (a, b) {
        (CustomValue::Text(x), CustomValue::Text(y)) => x.trim().to_lowercase() == y.trim().to_lowercase(),
        (CustomValue::Duration(x), CustomValue::Duration(y)) => x.minutes == y.minutes && x.elapsed == y.elapsed,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_read_and_write() {
        let key: FieldKey = "text12".parse().unwrap();
        assert_eq!((key.kind, key.number, key.to_string(), key.label()), (FieldKind::Text, 12, "text12".into(), "Text12".into()));
        assert_eq!("Finish10".parse::<FieldKey>().unwrap().to_string(), "finish10");
        for bad in ["text0", "text31", "cost11", "text", "7", "text01", "note1", "start"] {
            assert!(bad.parse::<FieldKey>().is_err(), "{bad}");
        }
        assert_eq!(FieldKey::all().count(), 120);
    }

    #[test]
    fn values_are_kept_by_key_in_json() {
        let mut values = CustomValues::new();
        put(&mut values, "text1".parse().unwrap(), Some(CustomValue::Text("Design".into())));
        put(&mut values, "flag2".parse().unwrap(), Some(CustomValue::Flag(true)));
        put(&mut values, "cost1".parse().unwrap(), Some(CustomValue::Number(12.5)));
        let json = serde_json::to_string(&values).unwrap();
        assert_eq!(json, r#"{"text1":{"text":"Design"},"cost1":{"number":12.5},"flag2":{"flag":true}}"#);
        assert_eq!(serde_json::from_str::<CustomValues>(&json).unwrap(), values);
        assert!(serde_json::from_str::<CustomValues>(r#"{"text99":{"text":"x"}}"#).is_err());
    }

    #[test]
    fn blank_values_are_not_kept() {
        let mut values = CustomValues::new();
        let key: FieldKey = "number1".parse().unwrap();
        put(&mut values, key, Some(CustomValue::Number(3.0)));
        put(&mut values, key, Some(CustomValue::Number(0.0)));
        put(&mut values, "flag1".parse().unwrap(), Some(CustomValue::Flag(false)));
        put(&mut values, "text1".parse().unwrap(), Some(CustomValue::Text(String::new())));
        assert!(values.is_empty());
    }

    #[test]
    fn a_value_must_fit_its_field() {
        let mut values = CustomValues::new();
        values.insert("date1".parse().unwrap(), CustomValue::Text("soon".into()));
        assert_eq!(misfit(&values).map(|k| k.to_string()).as_deref(), Some("date1"));
        values.clear();
        values.insert("number1".parse().unwrap(), CustomValue::Number(f64::NAN));
        assert!(misfit(&values).is_some());
    }
}
