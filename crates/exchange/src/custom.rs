//! What a file says about its custom fields, and the custom fields a plan gets from it.

use crate::{count, fields, listing};
use core_model::{CustomField, CustomValue, FieldKey, FieldOwner, Indicator, ListItem, Project, Rollup};
use std::collections::HashSet;

/// A custom field as a file describes it.
pub struct Described {
    pub owner: FieldOwner,
    pub key: FieldKey,
    /// The name it was given, if any.
    pub alias: Option<String>,
    /// The values to choose from, in their order.
    pub list: Vec<ListItem>,
    /// The list takes other values too.
    pub allow_other: bool,
    /// As the file writes it, with fields by their numbers.
    pub formula: Option<String>,
    /// Summary tasks use the formula too.
    pub summary_formula: bool,
    /// The code of the way summary tasks roll the field up.
    pub rollup: Option<u32>,
    pub indicators: Vec<Indicator>,
}

impl Described {
    pub fn new(owner: FieldOwner, key: FieldKey) -> Self {
        Self {
            owner,
            key,
            alias: None,
            list: vec![],
            allow_other: false,
            formula: None,
            summary_formula: false,
            rollup: None,
            indicators: vec![],
        }
    }

    /// The name to call it by in a note.
    pub fn label(&self) -> String {
        self.alias.clone().unwrap_or_else(|| self.key.label())
    }
}

/// A formula of the file as it is written here. Microsoft Project writes the fields a formula
/// reads by their number, `[MSPJ188743938]`, and dates month first. Nothing when it reads a
/// number that has no name here.
fn formula(text: &str, owner: FieldOwner) -> Option<String> {
    let named = scheduler::formula::rename_fields(text.trim(), |name| match name.strip_prefix("MSPJ") {
        Some(number) => {
            let number: u32 = number.parse().ok()?;
            match fields::of(number) {
                Some((o, key)) => (o == owner).then(|| key.label()),
                None => fields::built_in(owner, number).map(str::to_string),
            }
        }
        None => Some(name.to_string()),
    })?;
    Some(scheduler::formula::dates_from_file(&named))
}

/// The formula of a plan as it stands in an `.mpp`: the other way round. Nothing when it reads a field that has no
/// number.
pub fn formula_for_file(p: &Project, owner: FieldOwner, text: &str) -> Option<String> {
    scheduler::formula::unmistakable(p, owner, text.trim(), |name| {
        let number = match name.parse::<FieldKey>() {
            Ok(key) => fields::id(owner, key),
            Err(_) => fields::number(owner, name)?,
        };
        Some(format!("MSPJ{number}"))
    })
}

/// The same text for two values that `core_model::custom::same` calls the same. A list can be long.
fn as_one(v: &CustomValue) -> String {
    match v {
        CustomValue::Text(t) => t.trim().to_lowercase(),
        CustomValue::Duration(d) => format!("{} {}", d.minutes, d.elapsed),
        _ => format!("{v:?}"),
    }
}

/// The custom fields of the plan. A formula that cannot be read here is left out, with a note, and its
/// field keeps the values the file has.
pub fn custom_fields(described: Vec<Described>, notes: &mut Vec<String>) -> Vec<CustomField> {
    let mut named: Vec<CustomField> = vec![];
    let mut formulas = vec![];
    for d in described {
        if named.iter().any(|f| f.owner == d.owner && f.key == d.key) {
            continue;
        }
        let label = d.label();
        let alias = d.alias.filter(|a| !a.is_empty() && *a != d.key.label());
        let mut field = CustomField::named(d.owner, d.key, alias.as_deref().unwrap_or_default());
        let mut seen = HashSet::new();
        field.list = d.list.into_iter().filter(|i| !i.value.is_blank() && seen.insert(as_one(&i.value))).collect();
        field.allow_other = d.allow_other && !field.list.is_empty();
        if d.owner == FieldOwner::Task {
            field.rollup = d.rollup.and_then(Rollup::from_code).filter(|r| r.fits(d.key.kind));
        }
        if let Some(text) = d.formula.filter(|f| !f.trim().is_empty() && field.list.is_empty()) {
            field.formula = formula(&text, d.owner);
            field.summary_formula = d.summary_formula;
            if field.formula.is_none() {
                formulas.push(label);
            }
        }
        field.indicators = d.indicators;
        if !field.is_plain() {
            named.push(field);
        }
    }
    named.sort_by_key(|f| (f.owner, f.key));
    let mut scratch = Project::new("", chrono::NaiveDate::default());
    scratch.properties.custom_fields = named.clone();
    for f in &mut named {
        let Some(text) = &f.formula else { continue };
        if scheduler::formula::check(&scratch, f.owner, f.key, text).is_err() {
            formulas.push(scratch.field_name(f.owner, f.key));
            f.formula = None;
            f.summary_formula = false;
        }
    }
    named.retain(|f| !f.is_plain());
    if !formulas.is_empty() {
        notes.push(format!(
            "{} worked out by a formula in the file that cannot be read here. Here {} the values the file has, if any: {}.",
            count(formulas.len(), "custom field is", "custom fields are"),
            if formulas.len() == 1 { "it keeps" } else { "they keep" },
            listing(&formulas)
        ));
    }
    named
}
