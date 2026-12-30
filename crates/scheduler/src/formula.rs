//! Formulas of custom fields, such as `IIf([Finish] > [Deadline], "Late", "On time")`.
//!
//! The language is the one Microsoft Project documents for its formulas: fields in square
//! brackets, the operators of Basic, and its functions for numbers, text and dates. Durations
//! and work count in minutes, a percentage from 0 to 100, a date that is not set is "NA".

use crate::cpm::Calendars;
use crate::worktime::WorkTime;
use chrono::{Datelike, Duration as Span, Local, Months, NaiveDate, NaiveDateTime, Timelike};
use core_model::duration::{format_amount, Duration, TimeUnit};
use core_model::{custom, CustomField, CustomValue, FieldKey, FieldKind, FieldOwner, Project, Resource, Task};
use std::collections::HashMap;

/// What a formula works with.
#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Num(f64),
    Text(String),
    Date(NaiveDateTime),
    Bool(bool),
    /// A date that is not set.
    Na,
}

type Res<T> = Result<T, String>;

fn err<T>(message: impl Into<String>) -> Res<T> {
    Err(message.into())
}

// ---------------------------------------------------------------------------------------------
// Reading a formula
// ---------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Text(String),
    Date(NaiveDateTime),
    Field(String),
    Word(String),
    Op(&'static str),
    Open,
    Close,
    Comma,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Expr {
    Value(Val),
    Field(String),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Two(&'static str, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

const OPS: [&str; 13] = ["<=", ">=", "<>", "=", "<", ">", "+", "-", "*", "/", "\\", "^", "&"];

fn date_literal(text: &str) -> Option<NaiveDateTime> {
    let text = text.trim();
    let (day, time) = text.split_once(' ').unwrap_or((text, ""));
    let date = NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(day, "%d/%m/%Y"))
        .or_else(|_| NaiveDate::parse_from_str(day, "%d-%m-%Y"))
        .or_else(|_| NaiveDate::parse_from_str(day, "%d-%m-%y"))
        .ok()?;
    let (h, m) = match time.trim() {
        "" => (0, 0),
        t => {
            let (h, m) = t.split_once(':')?;
            (h.parse().ok()?, m.get(..2)?.parse().ok()?)
        }
    };
    date.and_hms_opt(h, m, 0)
}

fn tokens(text: &str) -> Res<Vec<Tok>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    let until = |from: usize, end: char| chars[from..].iter().position(|c| *c == end).map(|n| from + n);
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '[' {
            let end = until(i + 1, ']').ok_or("a field name is missing its closing ]")?;
            out.push(Tok::Field(chars[i + 1..end].iter().collect::<String>().trim().to_string()));
            i = end + 1;
        } else if c == '"' {
            // A quotation mark inside a text is written twice.
            let mut s = String::new();
            i += 1;
            loop {
                match (chars.get(i), chars.get(i + 1)) {
                    (Some('"'), Some('"')) => {
                        s.push('"');
                        i += 2;
                    }
                    (Some('"'), _) => break,
                    (Some(x), _) => {
                        s.push(*x);
                        i += 1;
                    }
                    (None, _) => return err("a text is missing its closing quotation mark"),
                }
            }
            out.push(Tok::Text(s));
            i += 1;
        } else if c == '#' {
            let end = until(i + 1, '#').ok_or("a date is missing its closing #")?;
            let inner: String = chars[i + 1..end].iter().collect();
            out.push(Tok::Date(date_literal(&inner).ok_or(format!("#{inner}# is not a date; write #2026-01-31#"))?));
            i = end + 1;
        } else if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit)) {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let s: String = chars[start..i].iter().collect();
            out.push(Tok::Num(s.parse().map_err(|_| format!("'{s}' is not a number"))?));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$') {
                i += 1;
            }
            out.push(Tok::Word(chars[start..i].iter().collect::<String>().trim_end_matches('$').to_lowercase()));
        } else if c == '(' {
            out.push(Tok::Open);
            i += 1;
        } else if c == ')' {
            out.push(Tok::Close);
            i += 1;
        } else if c == ',' || c == ';' {
            out.push(Tok::Comma);
            i += 1;
        } else {
            let rest: String = chars[i..chars.len().min(i + 2)].iter().collect();
            let op = OPS.iter().find(|o| rest.starts_with(**o)).ok_or(format!("'{c}' is not understood"))?;
            out.push(Tok::Op(op));
            i += op.len();
        }
    }
    Ok(out)
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }
    fn word(&self, w: &str) -> bool {
        matches!(self.peek(), Some(Tok::Word(x)) if x == w)
    }
    fn op(&mut self, among: &[&'static str]) -> Option<&'static str> {
        let found = match self.peek() {
            Some(Tok::Op(o)) => among.iter().find(|a| *a == o).copied(),
            Some(Tok::Word(w)) => among.iter().find(|a| *a == w).copied(),
            _ => None,
        };
        if found.is_some() {
            self.at += 1;
        }
        found
    }
    /// One level of operators that join from the left, above the level `next`.
    fn left(&mut self, among: &[&'static str], next: fn(&mut Self) -> Res<Expr>) -> Res<Expr> {
        let mut e = next(self)?;
        while let Some(op) = self.op(among) {
            e = Expr::Two(op, Box::new(e), Box::new(next(self)?));
        }
        Ok(e)
    }
    fn or(&mut self) -> Res<Expr> {
        self.left(&["or", "xor"], Self::and)
    }
    fn and(&mut self) -> Res<Expr> {
        self.left(&["and"], Self::not)
    }
    fn not(&mut self) -> Res<Expr> {
        if self.word("not") {
            self.at += 1;
            return Ok(Expr::Not(Box::new(self.not()?)));
        }
        self.compare()
    }
    fn compare(&mut self) -> Res<Expr> {
        self.left(&["<=", ">=", "<>", "=", "<", ">"], Self::join)
    }
    fn join(&mut self) -> Res<Expr> {
        self.left(&["&"], Self::sum)
    }
    fn sum(&mut self) -> Res<Expr> {
        self.left(&["+", "-"], Self::modulo)
    }
    fn modulo(&mut self) -> Res<Expr> {
        self.left(&["mod"], Self::whole)
    }
    fn whole(&mut self) -> Res<Expr> {
        self.left(&["\\"], Self::product)
    }
    fn product(&mut self) -> Res<Expr> {
        self.left(&["*", "/"], Self::sign)
    }
    fn sign(&mut self) -> Res<Expr> {
        if self.op(&["-"]).is_some() {
            return Ok(Expr::Neg(Box::new(self.sign()?)));
        }
        if self.op(&["+"]).is_some() {
            return self.sign();
        }
        self.power()
    }
    fn power(&mut self) -> Res<Expr> {
        let base = self.atom()?;
        if self.op(&["^"]).is_some() {
            return Ok(Expr::Two("^", Box::new(base), Box::new(self.sign()?)));
        }
        Ok(base)
    }
    fn atom(&mut self) -> Res<Expr> {
        let tok = self.toks.get(self.at).cloned().ok_or("the formula ends too soon")?;
        self.at += 1;
        Ok(match tok {
            Tok::Num(n) => Expr::Value(Val::Num(n)),
            Tok::Text(s) => Expr::Value(Val::Text(s)),
            Tok::Date(d) => Expr::Value(Val::Date(d)),
            Tok::Field(name) => Expr::Field(name),
            Tok::Open => {
                let e = self.or()?;
                self.close()?;
                e
            }
            // Not may also stand after an operator, as in `[Name] & Not [Milestone]`.
            Tok::Word(w) if w == "not" => Expr::Not(Box::new(self.not()?)),
            Tok::Word(w) => {
                if self.peek() == Some(&Tok::Open) {
                    self.at += 1;
                    let mut args = vec![];
                    if self.peek() == Some(&Tok::Close) {
                        self.at += 1;
                    } else {
                        loop {
                            args.push(self.or()?);
                            match self.toks.get(self.at) {
                                Some(Tok::Comma) => self.at += 1,
                                Some(Tok::Close) => {
                                    self.at += 1;
                                    break;
                                }
                                _ => return err(format!("{w}( is missing a comma or its closing bracket")),
                            }
                        }
                    }
                    Expr::Call(w, args)
                } else {
                    match constant(&w) {
                        Some(v) => Expr::Value(v),
                        // Now and Date may be written without brackets.
                        None if w == "now" || w == "date" => Expr::Call(w, vec![]),
                        None => return err(format!("'{w}' is not understood; a field is written in square brackets, a text in quotation marks")),
                    }
                }
            }
            Tok::Close => return err("a closing bracket has no opening bracket"),
            Tok::Comma => return err("a comma is out of place"),
            Tok::Op(o) => return err(format!("'{o}' is out of place")),
        })
    }
    fn close(&mut self) -> Res<()> {
        if self.peek() == Some(&Tok::Close) {
            self.at += 1;
            Ok(())
        } else {
            err("a closing bracket is missing")
        }
    }
}

fn constant(word: &str) -> Option<Val> {
    let units = [
        ("pjminutes", 3), ("pjelapsedminutes", 4), ("pjhours", 5), ("pjelapsedhours", 6), ("pjdays", 7),
        ("pjelapseddays", 8), ("pjweeks", 9), ("pjelapsedweeks", 10), ("pjmonths", 11), ("pjelapsedmonths", 12),
    ];
    match word {
        // In Basic, True is the number -1.
        "true" => Some(Val::Num(-1.0)),
        "false" => Some(Val::Num(0.0)),
        _ => units.iter().find(|(n, _)| *n == word).map(|(_, v)| Val::Num(f64::from(*v))),
    }
}

/// Reads a formula. A leading `=` is allowed.
pub(crate) fn parse(text: &str) -> Res<Expr> {
    let text = text.trim();
    let text = text.strip_prefix('=').unwrap_or(text);
    if text.trim().is_empty() {
        return err("the formula is empty");
    }
    let mut p = Parser { toks: tokens(text)?, at: 0 };
    let e = p.or()?;
    match p.peek() {
        None => Ok(e),
        Some(Tok::Close) => err("a closing bracket has no opening bracket"),
        Some(_) => err("two values stand side by side without an operator between them"),
    }
}

// ---------------------------------------------------------------------------------------------
// Fields
// ---------------------------------------------------------------------------------------------

/// The fields of tasks a formula can read, by the names Microsoft Project gives them.
const TASK_FIELDS: [&str; 51] = [
    "Name", "ID", "Unique ID", "Outline Level", "Outline Number", "WBS", "Notes", "Duration", "Start", "Finish",
    "Early Start", "Early Finish", "Late Start", "Late Finish", "Work", "Cost", "Fixed Cost", "Actual Cost",
    "Remaining Cost", "Actual Work", "Remaining Work", "Actual Duration", "Remaining Duration", "% Complete",
    "% Work Complete", "Total Slack", "Free Slack", "Priority", "Milestone", "Summary", "Critical", "Active",
    "Actual Start", "Actual Finish", "Deadline", "Constraint Date", "Baseline Start", "Baseline Finish",
    "Baseline Duration", "Baseline Work", "Baseline Cost", "Start Variance", "Finish Variance",
    "Duration Variance", "Work Variance", "Cost Variance", "Resource Names", "Overallocated", "Leveling Delay",
    "Current Date", "Status Date",
];
const RESOURCE_FIELDS: [&str; 17] = [
    "Name", "ID", "Unique ID", "Initials", "Group", "Code", "Email Address", "Type", "Material Label", "Max Units",
    "Standard Rate", "Overtime Rate", "Cost Per Use", "Work", "Cost", "Notes", "Current Date",
];

/// The names a formula of this owner can use besides the custom fields.
pub fn field_names(owner: FieldOwner) -> &'static [&'static str] {
    match owner {
        FieldOwner::Task => &TASK_FIELDS,
        FieldOwner::Resource => &RESOURCE_FIELDS,
    }
}

/// Whether two names in square brackets mean the same field: capitals and spaces do not count.
pub fn same_name(a: &str, b: &str) -> bool {
    squeeze(a) == squeeze(b)
}

fn squeeze(name: &str) -> String {
    name.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase()
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Ref {
    Custom(FieldKey),
    Built(&'static str),
}

/// What a name in square brackets stands for: a name the plan gave, `Text1`, or a built-in field.
fn resolve(p: &Project, owner: FieldOwner, name: &str) -> Option<Ref> {
    let want = squeeze(name);
    let fields = &p.properties.custom_fields;
    if let Some(f) = fields.iter().find(|f| f.owner == owner && !f.name.is_empty() && squeeze(&f.name) == want) {
        return Some(Ref::Custom(f.key));
    }
    if let Ok(key) = want.parse::<FieldKey>() {
        return Some(Ref::Custom(key));
    }
    field_names(owner).iter().find(|n| squeeze(n) == want).map(|n| Ref::Built(n))
}

/// Who a formula is worked out for.
#[derive(Clone, Copy)]
enum Holder<'a> {
    Task(usize, &'a Task),
    Resource(usize, &'a Resource),
}

impl Holder<'_> {
    fn owner(&self) -> FieldOwner {
        match self {
            Holder::Task(..) => FieldOwner::Task,
            Holder::Resource(..) => FieldOwner::Resource,
        }
    }
    fn custom(&self) -> &custom::CustomValues {
        match self {
            Holder::Task(_, t) => &t.custom,
            Holder::Resource(_, r) => &r.custom,
        }
    }
}

struct Env<'a> {
    p: &'a Project,
    project: &'a WorkTime,
    now: NaiveDateTime,
    parsed: HashMap<(FieldOwner, FieldKey), Res<Expr>>,
}

fn date(d: Option<NaiveDateTime>) -> Val {
    d.map_or(Val::Na, Val::Date)
}

fn plain(v: &CustomValue) -> Val {
    match v {
        CustomValue::Text(t) => Val::Text(t.clone()),
        CustomValue::Number(n) => Val::Num(*n),
        CustomValue::Date(d) => Val::Date(*d),
        CustomValue::Flag(on) => Val::Bool(*on),
        CustomValue::Duration(d) => Val::Num(d.minutes as f64),
    }
}

/// What an empty field counts as.
fn blank(kind: FieldKind) -> Val {
    match kind {
        FieldKind::Text => Val::Text(String::new()),
        FieldKind::Number | FieldKind::Cost | FieldKind::Duration => Val::Num(0.0),
        FieldKind::Flag => Val::Bool(false),
        FieldKind::Date | FieldKind::Start | FieldKind::Finish => Val::Na,
    }
}

impl Env<'_> {
    /// [Current Date]: today at eight in the morning, as Microsoft Project gives it.
    fn today(&self) -> NaiveDateTime {
        self.now.date().and_hms_opt(8, 0, 0).unwrap_or(self.now)
    }

    fn field(&self, h: Holder, name: &str, stack: &mut Vec<FieldKey>) -> Res<Val> {
        match resolve(self.p, h.owner(), name).ok_or(format!("there is no field called [{name}]"))? {
            Ref::Custom(key) => match self.parsed.get(&(h.owner(), key)) {
                Some(_) if stack.contains(&key) => err(format!("{} refers to itself", key.label())),
                Some(formula) => {
                    stack.push(key);
                    let v = formula.clone().and_then(|e| self.eval(&e, h, stack));
                    stack.pop();
                    // It counts as what the field would show.
                    Ok(convert(v?, key.kind).ok().flatten().map_or(blank(key.kind), |c| plain(&c)))
                }
                None => Ok(h.custom().get(&key).map_or(blank(key.kind), plain)),
            },
            Ref::Built(field) => Ok(match h {
                Holder::Task(i, t) => self.task(i, t, field),
                Holder::Resource(i, r) => self.resource(i, r, field),
            }),
        }
    }

    fn task(&self, index: usize, t: &Task, field: &str) -> Val {
        let c = &t.calc;
        let num = |n: i64| Val::Num(n as f64);
        let base = t.baselines.iter().find(|b| b.number == 0);
        match field {
            "Name" => Val::Text(t.name.clone()),
            "ID" => Val::Num(f64::from(c.id)),
            "Unique ID" => Val::Num(t.uid as f64),
            "Outline Level" => Val::Num(f64::from(t.outline_level)),
            "Outline Number" => Val::Text(c.outline.clone()),
            "WBS" => Val::Text(c.wbs.clone()),
            "Notes" => Val::Text(t.notes.clone()),
            "Duration" => num(c.duration),
            "Start" => Val::Date(c.start),
            "Finish" => Val::Date(c.finish),
            "Early Start" => Val::Date(c.early_start),
            "Early Finish" => Val::Date(c.early_finish),
            "Late Start" => Val::Date(c.late_start),
            "Late Finish" => Val::Date(c.late_finish),
            "Work" => num(c.work),
            "Cost" => Val::Num(c.cost),
            "Fixed Cost" => Val::Num(t.fixed_cost),
            "Actual Cost" => Val::Num(c.actual_cost),
            "Remaining Cost" => Val::Num(c.remaining_cost),
            "Actual Work" => num(c.actual_work),
            "Remaining Work" => num(c.remaining_work),
            "Actual Duration" => num(c.actual_duration),
            "Remaining Duration" => num(c.remaining_duration),
            "% Complete" => Val::Num(c.percent_complete.round()),
            "% Work Complete" => Val::Num(c.percent_work_complete.round()),
            "Total Slack" => num(c.total_slack),
            "Free Slack" => num(c.free_slack),
            "Priority" => Val::Num(f64::from(t.priority)),
            "Milestone" => Val::Bool(c.milestone),
            "Summary" => Val::Bool(self.p.is_summary(index)),
            "Critical" => Val::Bool(c.critical),
            "Active" => Val::Bool(t.active),
            "Actual Start" => date(t.actual_start),
            "Actual Finish" => date(t.actual_finish),
            "Deadline" => date(t.deadline),
            "Constraint Date" => date(t.constraint_date),
            "Baseline Start" => date(base.map(|b| b.start)),
            "Baseline Finish" => date(base.map(|b| b.finish)),
            "Baseline Duration" => num(base.map_or(0, |b| b.duration)),
            "Baseline Work" => num(base.map_or(0, |b| b.work)),
            "Baseline Cost" => Val::Num(base.map_or(0.0, |b| b.cost)),
            "Start Variance" => num(c.start_variance),
            "Finish Variance" => num(c.finish_variance),
            "Duration Variance" => num(c.duration_variance),
            "Work Variance" => num(c.work_variance),
            "Cost Variance" => Val::Num(c.cost_variance),
            "Resource Names" => Val::Text(self.p.format_resources(t.uid)),
            "Overallocated" => Val::Bool(c.overallocated),
            "Leveling Delay" => num(t.leveling_delay),
            "Status Date" => date(self.p.properties.status_date),
            _ => Val::Date(self.today()),
        }
    }

    fn resource(&self, index: usize, r: &Resource, field: &str) -> Val {
        let mine = || self.p.assignments.iter().filter(|a| a.resource_uid == r.uid);
        let rate = r.rate_at(0, self.now);
        match field {
            "Name" => Val::Text(r.name.clone()),
            "ID" => Val::Num(index as f64 + 1.0),
            "Unique ID" => Val::Num(r.uid as f64),
            "Initials" => Val::Text(r.initials.clone()),
            "Group" => Val::Text(r.group.clone()),
            "Code" => Val::Text(r.code.clone()),
            "Email Address" => Val::Text(r.email.clone()),
            // 0 work, 1 material, 2 cost.
            "Type" => Val::Num(f64::from(r.kind as u8)),
            "Material Label" => Val::Text(r.material_label.clone()),
            "Max Units" => Val::Num(r.max_units),
            "Standard Rate" => Val::Num(rate.standard),
            "Overtime Rate" => Val::Num(rate.overtime),
            "Cost Per Use" => Val::Num(rate.per_use),
            "Work" => Val::Num(mine().map(|a| a.work).sum::<i64>() as f64),
            "Cost" => Val::Num(mine().map(|a| a.cost).sum()),
            "Notes" => Val::Text(r.notes.clone()),
            _ => Val::Date(self.today()),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Working a formula out
// ---------------------------------------------------------------------------------------------

/// Day 0 of the dates Basic counts in.
fn epoch() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(1899, 12, 30).unwrap_or_default().and_hms_opt(0, 0, 0).unwrap_or_default()
}
fn serial(d: NaiveDateTime) -> f64 {
    (d - epoch()).num_seconds() as f64 / 86_400.0
}
fn from_serial(n: f64) -> Res<NaiveDateTime> {
    if !n.is_finite() || n.abs() > 3_000_000.0 {
        return err("the result is not a date");
    }
    Ok(epoch() + Span::seconds((n * 86_400.0).round() as i64))
}

/// A number as Basic writes it: up to 15 digits that count.
fn show_number(n: f64) -> String {
    if n == 0.0 || !n.is_finite() {
        return "0".into();
    }
    let places = (14 - n.abs().log10().floor() as i32).clamp(0, 15) as usize;
    let s = format!("{n:.places$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}
fn show_date(d: NaiveDateTime) -> String {
    d.format("%a %d-%m-%y").to_string()
}

fn text(v: &Val) -> String {
    match v {
        Val::Num(n) => show_number(*n),
        Val::Text(t) => t.clone(),
        Val::Date(d) => show_date(*d),
        Val::Bool(b) => if *b { "True" } else { "False" }.into(),
        Val::Na => "NA".into(),
    }
}

fn parse_number(s: &str) -> Option<f64> {
    let t = s.trim().replace(',', "");
    let (t, percent) = t.strip_suffix('%').map_or((t.as_str(), false), |x| (x, true));
    t.trim().parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| if percent { n / 100.0 } else { n })
}

fn number(v: &Val) -> Res<f64> {
    match v {
        Val::Num(n) => Ok(*n),
        // True is -1 in Basic.
        Val::Bool(b) => Ok(if *b { -1.0 } else { 0.0 }),
        Val::Date(d) => Ok(serial(*d)),
        Val::Text(t) => parse_number(t).ok_or(format!("\"{t}\" is not a number")),
        Val::Na => err("a date that is not set (NA) cannot be counted with"),
    }
}

fn truth(v: &Val) -> Res<bool> {
    match v {
        Val::Bool(b) => Ok(*b),
        Val::Num(n) => Ok(*n != 0.0),
        Val::Text(t) => match t.trim().to_lowercase().as_str() {
            "yes" | "true" => Ok(true),
            "no" | "false" | "" => Ok(false),
            _ => err(format!("\"{t}\" is neither yes nor no")),
        },
        Val::Date(_) => Ok(true),
        Val::Na => Ok(false),
    }
}

fn as_date(v: &Val) -> Res<Option<NaiveDateTime>> {
    match v {
        Val::Date(d) => Ok(Some(*d)),
        Val::Na => Ok(None),
        Val::Num(n) => from_serial(*n).map(Some),
        Val::Text(t) if t.trim().eq_ignore_ascii_case("na") || t.trim().is_empty() => Ok(None),
        Val::Text(t) => date_literal(t).map(Some).ok_or(format!("\"{t}\" is not a date")),
        Val::Bool(_) => err("yes or no is not a date"),
    }
}
fn a_date(v: &Val) -> Res<NaiveDateTime> {
    as_date(v)?.ok_or_else(|| "a date is not set (NA)".to_string())
}

/// What a comparison or `And`, `Or`, `Not` gives: -1 for true and 0 for false, as in Basic.
/// (A flag field, and IsNumeric and its like, give a true yes or no instead.)
fn yes(on: bool) -> Val {
    Val::Num(if on { -1.0 } else { 0.0 })
}

fn compare(a: &Val, b: &Val) -> Res<std::cmp::Ordering> {
    use std::cmp::Ordering::*;
    let dateish = |v: &Val| matches!(v, Val::Date(_) | Val::Na);
    if dateish(a) || dateish(b) {
        // A text that is no date comes after every date (seen in Microsoft Project for a text
        // on the left of `>`).
        let words = |v: &Val| matches!(v, Val::Text(_)) && as_date(v).is_err();
        match (words(a), words(b)) {
            (true, false) => return Ok(Greater),
            (false, true) => return Ok(Less),
            _ => {}
        }
        // A date that is not set comes after every date, as in Microsoft Project.
        return Ok(match (as_date(a)?, as_date(b)?) {
            (None, None) => Equal,
            (None, Some(_)) => Greater,
            (Some(_), None) => Less,
            (Some(x), Some(y)) => x.cmp(&y),
        });
    }
    // Texts are compared letter by letter, capitals before small letters.
    if let (Val::Text(x), Val::Text(y)) = (a, b) {
        return Ok(x.cmp(y));
    }
    match (number(a), number(b)) {
        (Ok(x), Ok(y)) => Ok(x.partial_cmp(&y).unwrap_or(Equal)),
        _ => Ok(text(a).cmp(&text(b))),
    }
}

/// Rounds halves to the even neighbour, as Basic does.
fn round_even(n: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    let x = n * scale;
    let floor = x.floor();
    let r = if ((x - floor) - 0.5).abs() < 1e-9 { if floor % 2.0 == 0.0 { floor } else { floor + 1.0 } } else { x.round() };
    r / scale
}

fn interval(name: &str) -> Res<&'static str> {
    Ok(match name.trim().to_lowercase().as_str() {
        "yyyy" => "year",
        "q" => "quarter",
        "m" => "month",
        "d" | "y" => "day",
        "w" => "weekday",
        "ww" => "week",
        "h" => "hour",
        "n" => "minute",
        "s" => "second",
        other => return err(format!("\"{other}\" is not an interval; use yyyy, q, m, d, ww, h, n or s")),
    })
}

fn add_months(d: NaiveDateTime, n: i64) -> Res<NaiveDateTime> {
    let months = Months::new(u32::try_from(n.unsigned_abs()).map_err(|_| "too many months")?);
    if n >= 0 { d.checked_add_months(months) } else { d.checked_sub_months(months) }.ok_or_else(|| "the date is out of range".into())
}

fn format_date(d: NaiveDateTime, pattern: &str) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    let month = MONTHS[d.month0() as usize];
    let day = DAYS[d.weekday().num_days_from_monday() as usize];
    let lower = pattern.to_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    let original: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let mut n = 1;
        while i + n < chars.len() && chars[i + n] == c {
            n += 1;
        }
        match (c, n) {
            ('y', 1 | 2) => out += &format!("{:02}", d.year() % 100),
            ('y', _) => out += &d.year().to_string(),
            ('m', 1) => out += &d.month().to_string(),
            ('m', 2) => out += &format!("{:02}", d.month()),
            ('m', 3) => out += &month[..3],
            ('m', _) => out += month,
            ('d', 1) => out += &d.day().to_string(),
            ('d', 2) => out += &format!("{:02}", d.day()),
            ('d', 3) => out += &day[..3],
            ('d', _) => out += day,
            ('h', 1) => out += &d.hour().to_string(),
            ('h', _) => out += &format!("{:02}", d.hour()),
            ('n', 1) => out += &d.minute().to_string(),
            ('n', _) => out += &format!("{:02}", d.minute()),
            ('s', _) => out += &format!("{:02}", d.second()),
            // The date separator, which is a hyphen here as in the dates the program shows.
            ('/', _) => out += &"-".repeat(n),
            _ => out.extend(&original[i..i + n]),
        }
        i += n;
    }
    out
}

fn format_number(n: f64, pattern: &str) -> String {
    let places = |p: &str| p.split_once('.').map_or(0, |(_, d)| d.chars().take_while(|c| *c == '0' || *c == '#').count());
    let named = match pattern.to_lowercase().as_str() {
        "fixed" => Some("0.00"),
        "standard" => Some("#,##0.00"),
        "percent" => Some("0.00%"),
        "general number" => return show_number(n),
        _ => None,
    };
    let pattern = named.unwrap_or(pattern);
    let first = pattern.find(['0', '#']).unwrap_or(pattern.len());
    let last = pattern.rfind(['0', '#', '.', ',']).map_or(first, |i| i + 1);
    let (before, core, after) = (&pattern[..first], &pattern[first..last], &pattern[last..]);
    if core.is_empty() {
        return pattern.to_string();
    }
    let value = if after.contains('%') { n * 100.0 } else { n };
    let digits = format!("{:.*}", places(core), value.abs());
    let (whole, fraction) = digits.split_once('.').map_or((digits.as_str(), ""), |(w, f)| (w, f));
    // Each 0 before the point is a digit that always shows.
    let least = core.split('.').next().unwrap_or("").matches('0').count();
    let whole = &format!("{whole:0>least$}");
    let mut grouped = String::new();
    if core.contains(',') {
        for (i, c) in whole.chars().enumerate() {
            if i > 0 && (whole.len() - i) % 3 == 0 {
                grouped.push(',');
            }
            grouped.push(c);
        }
    } else {
        grouped.push_str(whole);
    }
    let negative = value < 0.0 && digits.chars().any(|c| c.is_ascii_digit() && c != '0');
    format!("{}{before}{grouped}{}{fraction}{after}", if negative { "-" } else { "" }, if fraction.is_empty() { "" } else { "." })
}

impl Env<'_> {
    fn calendar(&self, name: Option<&Val>) -> Res<WorkTime> {
        let Some(name) = name else { return Ok(self.project.clone()) };
        let name = text(name);
        let found = self.p.calendars.iter().find(|c| c.name.eq_ignore_ascii_case(name.trim()));
        let uid = found.ok_or(format!("there is no calendar called \"{name}\""))?.uid;
        WorkTime::new(&self.p.calendars, uid).ok_or(format!("the calendar \"{name}\" has no working time"))
    }

    /// A length of time in minutes: a number, or a text such as "3d".
    fn minutes(&self, v: &Val) -> Res<i64> {
        match v {
            Val::Text(t) => match parse_number(t) {
                Some(n) => Ok(n.round() as i64),
                None => Duration::parse(t, &self.p.properties.time).map(|d| d.minutes).map_err(|e| e.to_string()),
            },
            other => Ok(number(other)?.round() as i64),
        }
    }

    fn eval(&self, e: &Expr, h: Holder, stack: &mut Vec<FieldKey>) -> Res<Val> {
        Ok(match e {
            Expr::Value(v) => v.clone(),
            Expr::Field(name) => self.field(h, name, stack)?,
            Expr::Neg(x) => Val::Num(-number(&self.eval(x, h, stack)?)?),
            Expr::Not(x) => yes(!truth(&self.eval(x, h, stack)?)?),
            Expr::Two(op, a, b) => {
                let (a, b) = (self.eval(a, h, stack)?, self.eval(b, h, stack)?);
                self.two(op, &a, &b)?
            }
            Expr::Call(name, args) => self.call(name, args, h, stack)?,
        })
    }

    fn two(&self, op: &str, a: &Val, b: &Val) -> Res<Val> {
        use std::cmp::Ordering::*;
        Ok(match op {
            "and" => yes(truth(a)? & truth(b)?),
            "or" => yes(truth(a)? | truth(b)?),
            "xor" => yes(truth(a)? ^ truth(b)?),
            "&" => Val::Text(text(a) + &text(b)),
            "=" => yes(compare(a, b)? == Equal),
            "<>" => yes(compare(a, b)? != Equal),
            "<" => yes(compare(a, b)? == Less),
            ">" => yes(compare(a, b)? == Greater),
            "<=" => yes(compare(a, b)? != Greater),
            ">=" => yes(compare(a, b)? != Less),
            "+" => match (a, b) {
                (Val::Text(x), Val::Text(y)) => Val::Text(format!("{x}{y}")),
                (Val::Date(d), n) | (n, Val::Date(d)) if !matches!(n, Val::Date(_)) => {
                    Val::Date(from_serial(serial(*d) + number(n)?)?)
                }
                _ => Val::Num(number(a)? + number(b)?),
            },
            "-" => match (a, b) {
                (Val::Date(d), n) if !matches!(n, Val::Date(_) | Val::Na) => Val::Date(from_serial(serial(*d) - number(n)?)?),
                _ => Val::Num(number(a)? - number(b)?),
            },
            "*" => Val::Num(number(a)? * number(b)?),
            "/" | "\\" | "mod" => {
                let (x, y) = (number(a)?, number(b)?);
                if y == 0.0 || (op != "/" && y.round() == 0.0) {
                    return err("division by zero");
                }
                match op {
                    "/" => Val::Num(x / y),
                    "\\" => Val::Num((x.round() / y.round()).trunc()),
                    _ => Val::Num(x.round() % y.round()),
                }
            }
            "^" => {
                let n = number(a)?.powf(number(b)?);
                if !n.is_finite() {
                    return err("the result is not a number");
                }
                Val::Num(n)
            }
            other => return err(format!("'{other}' is not understood")),
        })
    }

    fn call(&self, name: &str, args: &[Expr], h: Holder, stack: &mut Vec<FieldKey>) -> Res<Val> {
        let (least, most) = arity(name).ok_or(format!("there is no function called {name}"))?;
        if args.len() < least || args.len() > most {
            return err(wrong_count(name, least, most));
        }
        // These work out only the branch they take, so the other may fail.
        match name {
            "iif" => {
                let chosen = if truth(&self.eval(&args[0], h, stack)?)? { &args[1] } else { &args[2] };
                return self.eval(chosen, h, stack);
            }
            "switch" => {
                for pair in args.chunks(2) {
                    if truth(&self.eval(&pair[0], h, stack)?)? {
                        return self.eval(&pair[1], h, stack);
                    }
                }
                return Ok(Val::Text(String::new()));
            }
            "choose" => {
                let n = number(&self.eval(&args[0], h, stack)?)?.round();
                return match args.get(n as usize).filter(|_| n >= 1.0) {
                    Some(e) => self.eval(e, h, stack),
                    None => Ok(Val::Text(String::new())),
                };
            }
            _ => {}
        }
        let v: Vec<Val> = args.iter().map(|a| self.eval(a, h, stack)).collect::<Res<_>>()?;
        let num = |i: usize| number(&v[i]);
        let whole = |i: usize| number(&v[i]).map(|n| n.round() as i64);
        let s = |i: usize| text(&v[i]);
        let chars = |i: usize| text(&v[i]).chars().collect::<Vec<char>>();
        let time = &self.p.properties.time;
        Ok(match name {
            "abs" => Val::Num(num(0)?.abs()),
            "int" => Val::Num(num(0)?.floor()),
            "fix" => Val::Num(num(0)?.trunc()),
            "sgn" => Val::Num(match num(0)? {
                n if n > 0.0 => 1.0,
                n if n < 0.0 => -1.0,
                _ => 0.0,
            }),
            "sqr" => {
                let n = num(0)?;
                if n < 0.0 {
                    return err("the square root of a negative number");
                }
                Val::Num(n.sqrt())
            }
            "round" => Val::Num(round_even(num(0)?, if v.len() > 1 { whole(1)?.clamp(0, 9) as i32 } else { 0 })),
            "exp" => Val::Num(num(0)?.exp()),
            "log" => {
                let n = num(0)?;
                if n <= 0.0 {
                    return err("the logarithm of zero or less");
                }
                Val::Num(n.ln())
            }
            "len" => Val::Num(chars(0).len() as f64),
            "left" => Val::Text(chars(0).into_iter().take(whole(1)?.max(0) as usize).collect()),
            "right" => {
                let c = chars(0);
                let n = (whole(1)?.max(0) as usize).min(c.len());
                Val::Text(c[c.len() - n..].iter().collect())
            }
            "mid" => {
                let c = chars(0);
                let from = (whole(1)?.max(1) as usize - 1).min(c.len());
                let n = if v.len() > 2 { whole(2)?.max(0) as usize } else { c.len() };
                Val::Text(c[from..].iter().take(n).collect())
            }
            "trim" => Val::Text(s(0).trim().to_string()),
            "ltrim" => Val::Text(s(0).trim_start().to_string()),
            "rtrim" => Val::Text(s(0).trim_end().to_string()),
            "ucase" => Val::Text(s(0).to_uppercase()),
            "lcase" => Val::Text(s(0).to_lowercase()),
            "space" => Val::Text(" ".repeat(whole(0)?.clamp(0, 1000) as usize)),
            "replace" => Val::Text(if s(1).is_empty() { s(0) } else { s(0).replace(&s(1), &s(2)) }),
            "instr" => {
                // InStr(text, part) or InStr(start, text, part); 0 when it is not there.
                let (from, hay, needle) = if v.len() == 3 { (whole(0)?.max(1) as usize - 1, chars(1), chars(2)) } else { (0, chars(0), chars(1)) };
                let lower = |c: &[char]| c.iter().flat_map(|x| x.to_lowercase()).collect::<Vec<char>>();
                let (hay, needle) = (lower(&hay), lower(&needle));
                let found = (from..=hay.len().saturating_sub(needle.len()))
                    .find(|i| needle.is_empty() || hay.get(*i..i + needle.len()) == Some(&needle[..]));
                Val::Num(found.filter(|_| from <= hay.len()).map_or(0.0, |i| i as f64 + 1.0))
            }
            "cstr" => Val::Text(s(0)),
            // Str leaves room for a sign.
            "str" => Val::Text(match num(0)? {
                n if n >= 0.0 => format!(" {}", show_number(n)),
                n => show_number(n),
            }),
            "val" => {
                // The number a text begins with; 0 when it begins with none.
                let t = s(0);
                let t = t.trim_start();
                let end = t.char_indices().take_while(|(i, c)| c.is_ascii_digit() || *c == '.' || (*i == 0 && (*c == '-' || *c == '+'))).count();
                Val::Num(t[..end].parse().unwrap_or(0.0))
            }
            "cdbl" | "csng" | "ccur" => Val::Num(num(0)?),
            "cint" | "clng" => Val::Num(round_even(num(0)?, 0)),
            "cbool" => Val::Bool(truth(&v[0])?),
            "cdate" | "datevalue" | "projdatevalue" => date(as_date(&v[0])?),
            "isnumeric" => Val::Bool(number(&v[0]).is_ok()),
            "isdate" => Val::Bool(matches!(as_date(&v[0]), Ok(Some(_)))),
            "isnull" => Val::Bool(matches!(v[0], Val::Na)),
            "now" => Val::Date(self.now),
            "date" => Val::Date(self.now.date().and_hms_opt(0, 0, 0).unwrap_or(self.now)),
            "year" => Val::Num(f64::from(a_date(&v[0])?.year())),
            "month" => Val::Num(f64::from(a_date(&v[0])?.month())),
            "day" => Val::Num(f64::from(a_date(&v[0])?.day())),
            "hour" => Val::Num(f64::from(a_date(&v[0])?.hour())),
            "minute" => Val::Num(f64::from(a_date(&v[0])?.minute())),
            // Sunday is 1.
            "weekday" => Val::Num(f64::from(a_date(&v[0])?.weekday().num_days_from_sunday() + 1)),
            "dateserial" => {
                let first = NaiveDate::from_ymd_opt(whole(0)? as i32, 1, 1).ok_or("the year is out of range")?;
                let d = add_months(first.and_hms_opt(0, 0, 0).unwrap_or_default(), whole(1)? - 1)? + Span::days(whole(2)? - 1);
                Val::Date(d)
            }
            "dateadd" => {
                let (n, d) = (whole(1)?, a_date(&v[2])?);
                let span = |s: Span| d.checked_add_signed(s).ok_or_else(|| "the date is out of range".to_string());
                Val::Date(match interval(&s(0))? {
                    "year" => add_months(d, n * 12)?,
                    "quarter" => add_months(d, n * 3)?,
                    "month" => add_months(d, n)?,
                    "week" => span(Span::try_weeks(n).ok_or("too many weeks")?)?,
                    "day" | "weekday" => span(Span::try_days(n).ok_or("too many days")?)?,
                    "hour" => span(Span::try_hours(n).ok_or("too many hours")?)?,
                    "minute" => span(Span::try_minutes(n).ok_or("too many minutes")?)?,
                    _ => span(Span::try_seconds(n).ok_or("too many seconds")?)?,
                })
            }
            "datediff" => {
                let (a, b) = (a_date(&v[1])?, a_date(&v[2])?);
                let months = i64::from(b.year() - a.year()) * 12 + i64::from(b.month()) - i64::from(a.month());
                Val::Num(match interval(&s(0))? {
                    "year" => i64::from(b.year() - a.year()),
                    "quarter" => i64::from(b.year() - a.year()) * 4 + i64::from(b.month0() / 3) - i64::from(a.month0() / 3),
                    "month" => months,
                    // "ww" counts the Sundays passed, "w" the whole weeks.
                    "week" => {
                        let sunday = |d: NaiveDateTime| (d.date() - epoch().date()).num_days().div_euclid(7);
                        sunday(b) - sunday(a)
                    }
                    "weekday" => (b.date() - a.date()).num_days() / 7,
                    "day" => (b.date() - a.date()).num_days(),
                    "hour" => (b - a).num_hours(),
                    "minute" => (b - a).num_minutes(),
                    _ => (b - a).num_seconds(),
                } as f64)
            }
            "projdateadd" => Val::Date(self.calendar(v.get(2))?.add_working_duration(a_date(&v[0])?, self.minutes(&v[1])?.max(0))),
            "projdatesub" => Val::Date(self.calendar(v.get(2))?.subtract_working_duration(a_date(&v[0])?, self.minutes(&v[1])?.max(0))),
            "projdatediff" => {
                let (a, b) = (a_date(&v[0])?, a_date(&v[1])?);
                let c = self.calendar(v.get(2))?;
                Val::Num(if b >= a { c.working_duration_between(a, b) } else { -c.working_duration_between(b, a) } as f64)
            }
            "projdurvalue" => Val::Num(self.minutes(&v[0])? as f64),
            "projdurconv" => {
                let code = if v.len() > 1 { whole(1)? } else { 7 };
                let unit = match (code - 3) / 2 {
                    0 => TimeUnit::Minute,
                    1 => TimeUnit::Hour,
                    2 => TimeUnit::Day,
                    3 => TimeUnit::Week,
                    4 => TimeUnit::Month,
                    _ => return err("the unit of ProjDurConv is one of pjMinutes, pjHours, pjDays, pjWeeks, pjMonths"),
                };
                Val::Text(format_amount(self.minutes(&v[0])?, unit, code % 2 == 0, time))
            }
            "projdateconv" => Val::Text(as_date(&v[0])?.map_or("NA".into(), show_date)),
            "format" => match (&v[0], v.get(1)) {
                (x, None) => Val::Text(text(x)),
                (Val::Date(d), Some(p)) => Val::Text(match text(p).to_lowercase().as_str() {
                    "short date" => format_date(*d, "dd-mmm-yy"),
                    "long date" => format_date(*d, "dddd, mmmm d, yyyy"),
                    "general date" => format_date(*d, "dd-mm-yy hh:nn"),
                    _ => format_date(*d, &text(p)),
                }),
                (Val::Na, Some(_)) => Val::Text("NA".into()),
                (Val::Text(t), Some(_)) if parse_number(t).is_none() => Val::Text(t.clone()),
                (x, Some(p)) => Val::Text(format_number(number(x)?, &text(p))),
            },
            other => return err(format!("there is no function called {other}")),
        })
    }
}

/// How few and how many values a function takes.
fn arity(name: &str) -> Option<(usize, usize)> {
    Some(match name {
        "now" | "date" => (0, 0),
        "abs" | "int" | "fix" | "sgn" | "sqr" | "exp" | "log" | "len" | "trim" | "ltrim" | "rtrim" | "ucase" | "lcase"
        | "space" | "cstr" | "str" | "val" | "cdbl" | "csng" | "ccur" | "cint" | "clng" | "cbool" | "cdate"
        | "datevalue" | "projdatevalue" | "isnumeric" | "isdate" | "isnull" | "year" | "month" | "day" | "hour"
        | "minute" | "weekday" | "projdurvalue" | "projdateconv" => (1, 1),
        "round" | "format" | "projdurconv" => (1, 2),
        "left" | "right" => (2, 2),
        "mid" | "instr" | "projdateadd" | "projdatesub" | "projdatediff" => (2, 3),
        "iif" | "replace" | "dateserial" | "dateadd" | "datediff" => (3, 3),
        "switch" => (2, 40),
        "choose" => (2, 40),
        _ => return None,
    })
}

fn wrong_count(name: &str, least: usize, most: usize) -> String {
    let n = |n: usize| if n == 1 { "1 value".to_string() } else { format!("{n} values") };
    if least == most {
        format!("{name} takes {}", n(least))
    } else {
        format!("{name} takes {least} to {}", n(most))
    }
}

/// The functions a formula can use.
pub const FUNCTIONS: [&str; 56] = [
    "IIf", "Switch", "Choose", "Abs", "Int", "Fix", "Sgn", "Sqr", "Round", "Exp", "Log", "Len", "Left", "Right",
    "Mid", "Trim", "LTrim", "RTrim", "UCase", "LCase", "Space", "Replace", "InStr", "CStr", "Str", "Val", "CDbl",
    "CSng", "CCur", "CInt", "CLng", "CBool", "CDate", "DateValue", "IsNumeric", "IsDate", "IsNull", "Now", "Date",
    "Year", "Month", "Day", "Hour", "Minute", "Weekday", "DateSerial", "DateAdd", "DateDiff", "Format",
    "ProjDateAdd", "ProjDateSub", "ProjDateDiff", "ProjDateValue", "ProjDateConv", "ProjDurValue", "ProjDurConv",
];

/// Makes of a formula's result what its field holds. Nothing for a date that is not set.
fn convert(v: Val, kind: FieldKind) -> Res<Option<CustomValue>> {
    Ok(Some(match kind {
        // A yes or no that ends up in a text field reads Yes or No.
        FieldKind::Text => CustomValue::Text(match v {
            Val::Bool(on) => if on { "Yes" } else { "No" }.into(),
            other => text(&other),
        }),
        FieldKind::Number | FieldKind::Cost => {
            let n = number(&v)?;
            if !n.is_finite() {
                return err("the result is not a number");
            }
            CustomValue::Number(n)
        }
        FieldKind::Flag => CustomValue::Flag(truth(&v)?),
        FieldKind::Date | FieldKind::Start | FieldKind::Finish => match as_date(&v)? {
            Some(d) => CustomValue::Date(d),
            None => return Ok(None),
        },
        FieldKind::Duration => {
            let minutes = number(&v)?.round();
            if minutes.abs() >= 1e12 {
                return err("the duration is too long");
            }
            CustomValue::Duration(Duration { minutes: minutes as i64, elapsed: false, unit: TimeUnit::Day, estimated: false })
        }
    }))
}

/// The formula with every field name in square brackets put through `name`; texts in quotation
/// marks are left alone. Nothing when `name` has no answer for one of them.
pub fn rename_fields(formula: &str, name: impl FnMut(&str) -> Option<String>) -> Option<String> {
    rewrite(formula, name, |date| format!("#{date}#"))
}

/// A date as Microsoft Project writes it between `#` in a file: month first.
fn file_date(d: NaiveDateTime) -> String {
    let day = format!("{}/{}/{}", d.month(), d.day(), d.year());
    if d.hour() == 0 && d.minute() == 0 { day } else { format!("{day} {}:{:02}", d.hour(), d.minute()) }
}

/// The dates between `#` of a formula from a file, month first, as they are written here.
pub fn dates_from_file(formula: &str) -> String {
    let read = |text: &str| {
        let text = text.trim();
        let (day, time) = text.split_once(' ').unwrap_or((text, ""));
        let date = NaiveDate::parse_from_str(day, "%m/%d/%Y").ok()?;
        match time.trim() {
            "" => Some(date.format("%Y-%m-%d").to_string()),
            t => {
                let at = chrono::NaiveTime::parse_from_str(t, "%H:%M")
                    .or_else(|_| chrono::NaiveTime::parse_from_str(t, "%H:%M:%S"))
                    .or_else(|_| chrono::NaiveTime::parse_from_str(t, "%I:%M %p"))
                    .or_else(|_| chrono::NaiveTime::parse_from_str(t, "%I:%M:%S %p"))
                    .ok()?;
                Some(format!("{} {}", date.format("%Y-%m-%d"), at.format("%H:%M")))
            }
        }
    };
    rewrite(formula, |name| Some(name.to_string()), |date| format!("#{}#", read(date).as_deref().unwrap_or(date)))
        .unwrap_or_else(|| formula.to_string())
}

fn rewrite(formula: &str, mut name: impl FnMut(&str) -> Option<String>, mut date: impl FnMut(&str) -> String) -> Option<String> {
    let mut out = String::new();
    let mut rest = formula;
    while let Some(c) = rest.chars().next() {
        let close = match c {
            '"' => Some('"'),
            '#' => Some('#'),
            '[' => Some(']'),
            _ => None,
        };
        let end = close.and_then(|q| rest[1..].find(q)).map(|i| i + 2);
        match (c, end) {
            ('[', Some(end)) => {
                out.push('[');
                out.push_str(&name(rest[1..end - 1].trim())?);
                out.push(']');
                rest = &rest[end..];
            }
            ('#', Some(end)) => {
                out.push_str(&date(&rest[1..end - 1]));
                rest = &rest[end..];
            }
            (_, Some(end)) => {
                out.push_str(&rest[..end]);
                rest = &rest[end..];
            }
            _ => {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    Some(out)
}

/// The formula as Microsoft Project reads it from a file: custom fields by the name every plan
/// has for them (`Text1`), not by the name this plan gave, and dates month first.
pub fn portable(p: &Project, owner: FieldOwner, formula: &str) -> String {
    let plain = |name: &str| match resolve(p, owner, name) {
        Some(Ref::Custom(key)) => Some(key.label()),
        _ => Some(name.to_string()),
    };
    let month_first = |text: &str| format!("#{}#", date_literal(text).map_or_else(|| text.to_string(), file_date));
    rewrite(formula, plain, month_first).unwrap_or_else(|| formula.to_string())
}

/// The formula as it stands in an `.mpp`: every field by what `number` calls it, given what `portable` calls it. Such a
/// file has its dates in the order of whoever reads it, so one that could be another day there is put together from its
/// parts. Nothing when `number` has no answer.
pub fn unmistakable(p: &Project, owner: FieldOwner, formula: &str, mut number: impl FnMut(&str) -> Option<String>) -> Option<String> {
    let named = |name: &str| match resolve(p, owner, name)? {
        Ref::Custom(key) => number(&key.label()),
        Ref::Built(name) => number(name),
    };
    let date = |text: &str| match date_literal(text) {
        Some(d) if d.day() <= 12 && d.day() != d.month() => {
            let day = format!("DateSerial({},{},{})", d.year(), d.month(), d.day());
            match d.hour() * 60 + d.minute() {
                0 => day,
                minutes => format!("DateAdd(\"n\",{minutes},{day})"),
            }
        }
        Some(d) => format!("#{}#", file_date(d)),
        None => format!("#{text}#"),
    };
    rewrite(formula, named, date)
}

/// What a field shows when its formula cannot be worked out.
pub const ERROR: &str = "#ERROR";

fn names(e: &Expr, fields: &mut Vec<String>, calls: &mut Vec<(String, usize)>) {
    match e {
        Expr::Value(_) => {}
        Expr::Field(n) => fields.push(n.clone()),
        Expr::Neg(x) | Expr::Not(x) => names(x, fields, calls),
        Expr::Two(_, a, b) => {
            names(a, fields, calls);
            names(b, fields, calls);
        }
        Expr::Call(n, args) => {
            calls.push((n.clone(), args.len()));
            for a in args {
                names(a, fields, calls);
            }
        }
    }
}

/// Says what is wrong with a formula for this field, if anything: how it is written, a field or
/// function it names that does not exist, or a field that would be worked out from itself.
pub fn check(p: &Project, owner: FieldOwner, key: FieldKey, formula: &str) -> Result<(), String> {
    let uses = |text: &str| -> Res<Vec<FieldKey>> {
        let (mut fields, mut calls) = (vec![], vec![]);
        names(&parse(text)?, &mut fields, &mut calls);
        for (name, count) in calls {
            let (least, most) = arity(&name).ok_or(format!("there is no function called {name}"))?;
            if count < least || count > most {
                return err(wrong_count(&name, least, most));
            }
            if name == "switch" && count % 2 == 1 {
                return err("Switch takes pairs: a condition and its value");
            }
        }
        let mut customs = vec![];
        for name in fields {
            match resolve(p, owner, &name).ok_or(format!("there is no field called [{name}]"))? {
                Ref::Custom(k) => customs.push(k),
                Ref::Built(_) => {}
            }
        }
        Ok(customs)
    };
    // Follow the formulas this one reads, as far as they go.
    let mut seen = vec![key];
    let mut todo = uses(formula)?;
    while let Some(k) = todo.pop() {
        if k == key {
            return err(format!("{} would be worked out from itself", p.field_name(owner, key)));
        }
        if seen.contains(&k) {
            continue;
        }
        seen.push(k);
        if let Some(text) = p.custom_field(owner, k).and_then(|f| f.formula.as_deref()) {
            todo.extend(uses(text).unwrap_or_default());
        }
    }
    Ok(())
}

/// Works out one formula for one task, without keeping the result: for trying a formula out.
pub fn try_on_task(p: &Project, uid: core_model::Uid, key: FieldKey, formula: &str) -> Result<Option<CustomValue>, String> {
    let calendars = Calendars::new(p).map_err(|e| e.to_string())?;
    let env = env(p, &calendars);
    let index = p.index_of(uid).ok_or("that task does not exist")?;
    let v = env.eval(&parse(formula)?, Holder::Task(index, &p.tasks[index]), &mut vec![key])?;
    convert(v, key.kind)
}

fn env<'a>(p: &'a Project, calendars: &'a Calendars) -> Env<'a> {
    let now = Local::now().naive_local();
    let parsed = p
        .properties
        .custom_fields
        .iter()
        .filter_map(|f| Some(((f.owner, f.key), parse(f.formula.as_deref()?))))
        .collect();
    Env { p, project: &calendars.project, now: now.with_second(0).and_then(|n| n.with_nanosecond(0)).unwrap_or(now), parsed }
}

/// Gives every field with a formula its value, on every task and resource. A formula that
/// cannot be worked out leaves `#ERROR` in a text field and nothing in any other.
pub(crate) fn apply(p: &mut Project, calendars: &Calendars) {
    work_out_formulas(p, calendars);
    roll_up(p);
}

/// Gives every summary task its value of the fields that are rolled up, from the tasks under
/// it. The lowest summary tasks first, since an average of the first level reads theirs.
fn roll_up(p: &mut Project) {
    let fields: Vec<(FieldKey, core_model::Rollup)> = p
        .properties
        .custom_fields
        .iter()
        .filter(|f| f.owner == FieldOwner::Task)
        .filter_map(|f| Some((f.key, f.rollup?)))
        .collect();
    for (key, how) in fields {
        for i in (0..p.tasks.len()).rev() {
            if !p.is_summary(i) {
                continue;
            }
            let under = i + 1..p.subtree(i).end;
            let level = p.tasks[i].outline_level;
            let first: Vec<usize> = under.clone().filter(|j| p.tasks[*j].outline_level == level + 1).collect();
            let leaves: Vec<usize> = under.clone().filter(|j| !p.is_summary(*j)).collect();
            let value = rolled(p, key, how, &first, &leaves, under.len());
            custom::put(&mut p.tasks[i].custom, key, value);
        }
    }
}

/// The value that a field which is rolled up has for the plan as a whole.
pub fn whole(p: &Project, f: &CustomField) -> Option<CustomValue> {
    let first: Vec<usize> = (0..p.tasks.len()).filter(|i| p.tasks[*i].outline_level == 1).collect();
    let leaves: Vec<usize> = (0..p.tasks.len()).filter(|i| !p.is_summary(*i)).collect();
    rolled(p, f.key, f.rollup?, &first, &leaves, p.tasks.len())
}

/// The value a summary task gets: from the tasks under it that are not summary tasks, or from
/// those one level under it for the average of the first level. As in Microsoft Project, a task
/// without a number, a cost or a duration counts as 0, and one without a date does not count.
fn rolled(p: &Project, key: FieldKey, how: core_model::Rollup, first: &[usize], leaves: &[usize], all: usize) -> Option<CustomValue> {
    use core_model::Rollup::*;
    let count = |n: usize| Some(CustomValue::Number(n as f64));
    match how {
        CountAll => return count(all),
        CountFirst => return count(first.len()),
        CountLeaves => return count(leaves.len()),
        _ => {}
    }
    let from = if how == AverageFirst { first } else { leaves };
    let values: Vec<&CustomValue> = from.iter().filter_map(|i| p.tasks[*i].custom.get(&key)).collect();
    let number = |mut numbers: Vec<f64>| -> Option<f64> {
        numbers.resize(from.len(), 0.0);
        let n = numbers.len() as f64;
        match how {
            _ if numbers.is_empty() => None,
            Sum => Some(numbers.iter().sum()),
            Maximum => numbers.iter().copied().reduce(f64::max),
            Minimum => numbers.iter().copied().reduce(f64::min),
            _ => Some(numbers.iter().sum::<f64>() / n),
        }
    };
    match key.kind {
        FieldKind::Text => None,
        FieldKind::Number | FieldKind::Cost => {
            let numbers = values.iter().filter_map(|v| if let CustomValue::Number(n) = v { Some(*n) } else { None }).collect();
            number(numbers).map(CustomValue::Number)
        }
        FieldKind::Duration => {
            let lengths: Vec<&core_model::Duration> =
                values.iter().filter_map(|v| if let CustomValue::Duration(d) = v { Some(d) } else { None }).collect();
            let minutes = number(lengths.iter().map(|d| d.minutes as f64).collect())?;
            Some(CustomValue::Duration(core_model::Duration { minutes: minutes.round() as i64, ..**lengths.first()? }))
        }
        FieldKind::Date | FieldKind::Start | FieldKind::Finish => {
            let dates = values.iter().filter_map(|v| if let CustomValue::Date(d) = v { Some(*d) } else { None });
            if how == Maximum { dates.max() } else { dates.min() }.map(CustomValue::Date)
        }
        FieldKind::Flag => {
            let yes = values.iter().filter(|v| matches!(v, CustomValue::Flag(true))).count();
            let on = if how == Maximum { yes > 0 } else { yes > 0 && yes == from.len() };
            on.then_some(CustomValue::Flag(true))
        }
    }
}

fn work_out_formulas(p: &mut Project, calendars: &Calendars) {
    let fields: Vec<CustomField> = p.properties.custom_fields.iter().filter(|f| f.formula.is_some()).cloned().collect();
    if fields.is_empty() {
        return;
    }
    let env = env(p, calendars);
    let work_out = |f: &CustomField, h: Holder| -> Option<CustomValue> {
        let result = match env.parsed.get(&(f.owner, f.key)) {
            Some(Ok(e)) => env.eval(e, h, &mut vec![f.key]).and_then(|v| convert(v, f.key.kind)),
            _ => err("the formula cannot be read"),
        };
        result.unwrap_or_else(|_| (f.key.kind == FieldKind::Text).then(|| CustomValue::Text(ERROR.into())))
    };
    let mut for_tasks = vec![];
    let mut for_resources = vec![];
    for f in &fields {
        match f.owner {
            FieldOwner::Task => {
                for (i, t) in p.tasks.iter().enumerate() {
                    let skip = !f.summary_formula && p.is_summary(i);
                    for_tasks.push((i, f.key, if skip { None } else { work_out(f, Holder::Task(i, t)) }));
                }
            }
            FieldOwner::Resource => {
                for (i, r) in p.resources.iter().enumerate() {
                    for_resources.push((i, f.key, work_out(f, Holder::Resource(i, r))));
                }
            }
        }
    }
    drop(env);
    for (i, key, value) in for_tasks {
        custom::put(&mut p.tasks[i].custom, key, value);
    }
    for (i, key, value) in for_resources {
        custom::put(&mut p.resources[i].custom, key, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::{Assignment, Baseline};

    /// As Microsoft Project has it: 10, 20 days and a date on one of two tasks, and nothing on the other.
    #[test]
    fn a_task_without_a_value_counts_as_nought_in_a_roll_up() {
        use core_model::Rollup::*;
        let mut p = Project::new("Gaps", NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
        for (uid, level) in [(1, 1), (2, 2), (3, 2)] {
            p.tasks.push(Task { outline_level: level, ..Task::new(uid, "One", Duration::days(1)) });
        }
        let day = date_literal("2026-02-10 08:00").unwrap();
        let number = |n| Some(CustomValue::Number(n));
        for (how, name, value, sum) in [
            (Minimum, "number1", number(10.0), None),
            (Maximum, "number2", number(10.0), number(10.0)),
            (Maximum, "cost1", number(-5.0), None),
            (Sum, "number3", number(10.0), number(10.0)),
            (Average, "number4", number(10.0), number(5.0)),
            (AverageFirst, "number5", number(10.0), number(5.0)),
            (Average, "duration1", Some(CustomValue::Duration(Duration::days(2))), Some(CustomValue::Duration(Duration::days(1)))),
            (Minimum, "date1", Some(CustomValue::Date(day)), Some(CustomValue::Date(day))),
            (Minimum, "flag1", Some(CustomValue::Flag(true)), None),
            (Maximum, "flag2", Some(CustomValue::Flag(true)), Some(CustomValue::Flag(true))),
        ] {
            let key: FieldKey = name.parse().unwrap();
            custom::put(&mut p.tasks[1].custom, key, value);
            p.properties.custom_fields.push(CustomField { rollup: Some(how), ..CustomField::named(FieldOwner::Task, key, "") });
            roll_up(&mut p);
            assert_eq!(p.tasks[0].custom.get(&key).cloned(), sum, "{name}");
            assert_eq!(whole(&p, p.properties.custom_fields.last().unwrap()), sum.or(number(0.0).filter(|_| name == "cost1" || name == "number1")), "{name}");
        }
    }

    /// Two tasks from Monday 5 January 2026: "Build shed" of 5 days for Ann at 50 an hour, half
    /// done, with a deadline and a baseline; and "Paint" of 2 days after it.
    fn plan() -> Project {
        let mut p = Project::new("Shed", NaiveDate::from_ymd_opt(2026, 1, 5).unwrap());
        let ann = p.alloc_uid();
        p.resources.push(Resource::work(ann, "Ann", 50.0));
        let (a, b) = (p.alloc_uid(), p.alloc_uid());
        let mut build = Task::new(a, "Build shed", Duration::days(5));
        build.percent_complete = 50.0;
        build.deadline = date_literal("2026-01-08 17:00");
        build.priority = 700;
        build.notes = "Order the timber first".into();
        build.custom.insert("number1".parse().unwrap(), CustomValue::Number(4.0));
        build.custom.insert("text2".parse().unwrap(), CustomValue::Text("North".into()));
        build.baselines.push(Baseline {
            number: 0,
            start: date_literal("2026-01-05 08:00").unwrap(),
            finish: date_literal("2026-01-08 17:00").unwrap(),
            duration: 4 * 480,
            work: 4 * 480,
            cost: 1600.0,
        });
        let mut paint = Task::new(b, "Paint", Duration::days(2));
        paint.predecessors.push(core_model::Dependency::fs(a));
        p.tasks = vec![build, paint];
        let uid = p.alloc_uid();
        let mut work = Assignment::new(uid, a, ann, 1.0);
        work.work = 5 * 480;
        p.assignments.push(work);
        crate::schedule(&mut p).unwrap();
        p
    }

    /// What a formula gives for the first task, in a field of this kind, as the field would show it.
    fn of(p: &Project, field: &str, formula: &str) -> String {
        let key: FieldKey = field.parse().unwrap();
        match try_on_task(p, p.tasks[0].uid, key, formula) {
            Ok(None) => "NA".into(),
            Ok(Some(CustomValue::Text(t))) => t,
            Ok(Some(CustomValue::Number(n))) => show_number(n),
            Ok(Some(CustomValue::Flag(on))) => if on { "Yes" } else { "No" }.into(),
            Ok(Some(CustomValue::Date(d))) => d.format("%Y-%m-%d %H:%M").to_string(),
            Ok(Some(CustomValue::Duration(d))) => d.format(&p.properties.time),
            Err(e) => format!("! {e}"),
        }
    }

    #[test]
    fn numbers_and_operators() {
        let p = plan();
        for (formula, want) in [
            ("1 + 2 * 3", "7"),
            ("(1 + 2) * 3", "9"),
            ("=10 / 4", "2.5"),
            ("10 \\ 4", "2"),
            ("10 Mod 4", "2"),
            ("2 ^ 3 ^ 2", "512"),
            ("-2 ^ 2", "-4"),
            ("- 3 + 5", "2"),
            ("Abs(-3.5) + Int(-3.5) + Fix(-3.5) + Sgn(-9)", "-4.5"),
            ("Round(2.5) + Round(3.5) + Round(1.2345, 2)", "7.23"),
            ("Sqr(16)", "4"),
            ("Val(\"12 days\") + CInt(\"3\") + CDbl(\"0.5\")", "15.5"),
            ("\"4\" * 2", "8"),
            ("[Number1] * 2 + [Number5]", "8"),
            ("1 / 0", "! division by zero"),
            ("Sqr(-1)", "! the square root of a negative number"),
            ("\"four\" * 2", "! \"four\" is not a number"),
        ] {
            assert_eq!(of(&p, "number2", formula), want, "{formula}");
        }
    }

    #[test]
    fn text() {
        let p = plan();
        for (formula, want) in [
            ("[Name] & \" (\" & [Priority] & \")\"", "Build shed (700)"),
            ("\"a\" + \"b\"", "ab"),
            ("UCase(Left([Name], 5)) & LCase(Right([Name], 4)) & Mid([Name], 7, 2) & Len([Name])", "BUILDshedsh10"),
            ("Mid([Name], 7)", "shed"),
            ("\"[\" & Trim(\"  x  \") & \"]\"", "[x]"),
            ("InStr([Name], \"SHED\") & \",\" & InStr(8, [Name], \"d\") & \",\" & InStr([Name], \"zz\")", "7,10,0"),
            ("Replace([Name], \"shed\", \"barn\")", "Build barn"),
            ("\"She said \"\"no\"\"\"", "She said \"no\""),
            ("[Text2] & [Text3] & \"!\"", "North!"),
            ("[Notes]", "Order the timber first"),
            ("[Resource Names]", "Ann"),
            ("[Milestone] & \"/\" & [Critical] & \"/\" & ([Priority] > 500)", "False/True/-1"),
            ("True & \" \" & False & \" \" & (1 = 1) & \" \" & Not [Milestone]", "-1 0 -1 -1"),
            ("[Critical]", "Yes"),
            ("IsNumeric(\"12\")", "Yes"),
            ("CStr([Critical]) & CBool(0)", "TrueFalse"),
            ("Str(5) & \"|\" & Str(-2) & \"|\" & 10 / 4 & \"|\" & 1 / 3", " 5|-2|2.5|0.333333333333333"),
            ("Format([Start], \"dd/mm/yyyy\") & \" \" & Format([Start], \"Short Date\") & \" \" & Format([Start], \"Long Date\")", "05-01-2026 05-Jan-26 Monday, January 5, 2026"),
            ("Format(1234.5, \"#,##0.00\") & \" \" & Format(0.256, \"0%\") & \" \" & Format(7, \"000\")", "1,234.50 26% 007"),
            ("Format([Start], \"dddd d mmmm yyyy\") & \"; \" & Format([Finish], \"dd/mm/yy hh:nn\")", "Monday 5 January 2026; 09-01-26 17:00"),
            ("ProjDurConv([Duration]) & \", \" & ProjDurConv([Duration], pjHours) & \", \" & ProjDurConv([Duration], pjWeeks)", "5 days, 40 hrs, 1 wk"),
            ("[Start]", "Mon 05-01-26"),
            ("[Actual Finish]", "NA"),
        ] {
            assert_eq!(of(&p, "text1", formula), want, "{formula}");
        }
    }

    #[test]
    fn choices() {
        let p = plan();
        for (formula, want) in [
            ("IIf([Finish] > [Deadline], \"Late\", \"On time\")", "Late"),
            ("IIf([% Complete] >= 50 And Not [Milestone], \"Half way\", \"Early days\")", "Half way"),
            ("IIf([Number1] = 0, \"none\", 100 / [Number1])", "25"),
            // Only the branch taken is worked out.
            ("IIf(True, \"fine\", 1 / 0)", "fine"),
            ("Switch([Priority] < 500, \"Low\", [Priority] < 800, \"Medium\", True, \"High\")", "Medium"),
            ("Choose(2, \"one\", \"two\", \"three\") & Choose(9, \"one\")", "two"),
            // Capitals count when texts are compared, but not when one is looked for in another.
            ("IIf([Text2] = \"north\", \"same\", \"other\") & IIf(\"a\" < \"B\", \"lt\", \"ge\")", "otherge"),
            ("IIf(\"10\" > 9 Or False Xor False, \"y\", \"n\")", "y"),
            // A date that is not set comes after every date.
            ("IIf([Actual Finish] = ProjDateValue(\"NA\"), \"open\", \"closed\")", "open"),
            ("IIf([Actual Finish] > [Finish], \"after\", \"before\")", "after"),
        ] {
            assert_eq!(of(&p, "text1", formula), want, "{formula}");
        }
        assert_eq!(of(&p, "flag1", "[Finish] > [Deadline]"), "Yes");
        assert_eq!(of(&p, "flag1", "[Number1] - 4"), "No");
        assert_eq!(of(&p, "flag1", "\"maybe\""), "! \"maybe\" is neither yes nor no");
    }

    #[test]
    fn dates_and_durations() {
        let p = plan();
        for (formula, want) in [
            ("[Finish]", "2026-01-09 17:00"),
            ("[Start] + 7", "2026-01-12 08:00"),
            ("[Deadline] - 1", "2026-01-07 17:00"),
            ("DateAdd(\"m\", 1, [Start])", "2026-02-05 08:00"),
            ("DateAdd(\"yyyy\", -1, #2024-02-29#)", "2023-02-28 00:00"),
            ("DateAdd(\"ww\", 2, [Start])", "2026-01-19 08:00"),
            ("DateSerial(Year([Start]), Month([Start]) + 1, 0)", "2026-01-31 00:00"),
            ("DateValue(\"2026-03-01\")", "2026-03-01 00:00"),
            // Working time: five days on from Friday afternoon is the Friday after.
            ("ProjDateAdd([Finish], \"5d\")", "2026-01-16 17:00"),
            ("ProjDateAdd([Start], 480)", "2026-01-05 17:00"),
            ("ProjDateAdd([Start], \"1d\", \"24 Hours\")", "2026-01-05 16:00"),
            ("ProjDateSub([Finish], [Duration])", "2026-01-05 08:00"),
            ("[Actual Finish]", "NA"),
            ("[Baseline Finish]", "2026-01-08 17:00"),
            ("[Actual Finish] + 1", "! a date that is not set (NA) cannot be counted with"),
            ("ProjDateAdd([Start], 1, \"Weekend\")", "! there is no calendar called \"Weekend\""),
        ] {
            assert_eq!(of(&p, "date1", formula), want, "{formula}");
        }
        for (formula, want) in [
            ("[Duration]", "2400"),
            ("[Work] / 60", "40"),
            ("[Cost] + [Baseline Cost]", "3600"),
            ("[Finish Variance] / 480", "1"),
            ("[Duration] - [Baseline Duration]", "480"),
            ("[Remaining Duration] / [Duration]", "0.5"),
            ("DateDiff(\"d\", [Start], [Finish])", "4"),
            ("DateDiff(\"ww\", [Start], #2026-02-02#) + DateDiff(\"m\", [Start], #2027-03-01#) + DateDiff(\"yyyy\", [Start], #2027-03-01#)", "19"),
            // Weeks are counted by the Sundays passed: Thursday 22 January to Monday 2 February is two.
            ("DateDiff(\"ww\", #2026-01-22#, #2026-02-02#) * 10 + DateDiff(\"w\", #2026-01-22#, #2026-02-02#)", "21"),
            ("[Finish] > [Deadline]", "-1"),
            // `&` comes before a comparison, and a text that is no date is past every date.
            ("\"x\" & \" \" & [Finish] > [Start]", "-1"),
            ("([Finish] > [Deadline]) + [Critical] + True", "-3"),
            ("DateDiff(\"h\", [Start], [Start] + 0.5)", "12"),
            ("ProjDateDiff([Start], [Finish]) / 480", "5"),
            ("ProjDateDiff([Finish], [Start])", "-2400"),
            ("ProjDurValue(\"2w\")", "4800"),
            ("Weekday([Start]) * 100 + Day([Finish]) + Hour([Start])", "217"),
            ("[ID] + [Unique ID] * 0 + [Outline Level]", "2"),
        ] {
            assert_eq!(of(&p, "number2", formula), want, "{formula}");
        }
        assert_eq!(of(&p, "duration1", "[Duration] * 2"), "10 days");
        assert_eq!(of(&p, "duration1", "ProjDateDiff([Baseline Finish], [Finish])"), "1 day");
        assert_eq!(of(&p, "duration1", "0 - [Duration]"), "-5 days");
        assert_eq!(of(&p, "cost1", "[Cost] * 1.1"), "2200");
    }

    #[test]
    fn what_is_written_wrongly_says_so() {
        let p = plan();
        let key: FieldKey = "text1".parse().unwrap();
        let wrong = |f: &str| check(&p, FieldOwner::Task, key, f).unwrap_err();
        assert_eq!(wrong(""), "the formula is empty");
        assert_eq!(wrong("[Durration] * 2"), "there is no field called [Durration]");
        assert_eq!(wrong("[Standard Rate]"), "there is no field called [Standard Rate]");
        assert_eq!(wrong("Lenght([Name])"), "there is no function called lenght");
        assert_eq!(wrong("Left([Name])"), "left takes 2 values");
        assert_eq!(wrong("IIf([Milestone], 1)"), "iif takes 3 values");
        assert_eq!(wrong("Switch(True, 1, False)"), "Switch takes pairs: a condition and its value");
        assert_eq!(wrong("([Duration] + 1"), "a closing bracket is missing");
        assert_eq!(wrong("[Duration] + 1)"), "a closing bracket has no opening bracket");
        assert_eq!(wrong("[Duration"), "a field name is missing its closing ]");
        assert_eq!(wrong("\"open"), "a text is missing its closing quotation mark");
        assert_eq!(wrong("[Duration] 2"), "two values stand side by side without an operator between them");
        assert_eq!(wrong("[Duration] * "), "the formula ends too soon");
        assert_eq!(wrong("* 2"), "'*' is out of place");
        assert_eq!(wrong("#soon#"), "#soon# is not a date; write #2026-01-31#");
        assert!(wrong("Duration * 2").starts_with("'duration' is not understood"));
        assert_eq!(wrong("[Text1] & \"x\""), "Text1 would be worked out from itself");
        assert!(check(&p, FieldOwner::Task, key, "[duration]/[ % complete ]").is_ok());
        assert!(check(&p, FieldOwner::Resource, key, "[Standard Rate] * 8 & [Group]").is_ok());
    }

    #[test]
    fn fields_with_formulas_are_filled_in_when_the_plan_is_scheduled() {
        let mut p = plan();
        let field = |owner, key: &str, name: &str, formula: &str| CustomField {
            formula: Some(formula.into()),
            ..CustomField::named(owner, key.parse().unwrap(), name)
        };
        p.properties.custom_fields = vec![
            field(FieldOwner::Task, "text1", "Size", "IIf([Days] > 3, \"Big\", \"Small\")"),
            // By the name the plan gave another formula's field.
            field(FieldOwner::Task, "number3", "Days", "[Duration] / 480"),
            field(FieldOwner::Task, "number4", "", "100 / ([Number3] - 2)"),
            field(FieldOwner::Task, "text5", "", "\"1 in \" & 1 / ([Days] - 2)"),
            field(FieldOwner::Task, "date2", "", "[Deadline]"),
            field(FieldOwner::Resource, "cost1", "Day rate", "[Standard Rate] * 8"),
            field(FieldOwner::Resource, "text1", "", "[Name] & \": \" & [Work] / 60 & \"h\""),
        ];
        crate::schedule(&mut p).unwrap();
        let shows = |p: &Project, i: usize, key: &str| match p.tasks[i].custom.get(&key.parse().unwrap()) {
            None => "-".to_string(),
            Some(CustomValue::Text(t)) => t.clone(),
            Some(CustomValue::Number(n)) => show_number(*n),
            Some(other) => format!("{other:?}"),
        };
        assert_eq!([shows(&p, 0, "text1"), shows(&p, 0, "number3"), shows(&p, 1, "text1"), shows(&p, 1, "number3")], ["Big", "5", "Small", "2"]);
        // What cannot be worked out shows as an error in a text field and as nothing elsewhere.
        assert_eq!([shows(&p, 1, "number4"), shows(&p, 1, "text5"), shows(&p, 0, "text5")], ["-", ERROR, "1 in 0.333333333333333"]);
        assert!(p.tasks[0].custom.contains_key(&"date2".parse().unwrap()));
        assert!(!p.tasks[1].custom.contains_key(&"date2".parse().unwrap()));
        let ann = &p.resources[0].custom;
        assert_eq!(ann.get(&"cost1".parse().unwrap()), Some(&CustomValue::Number(400.0)));
        assert_eq!(ann.get(&"text1".parse().unwrap()), Some(&CustomValue::Text("Ann: 40h".into())));
        // A change to the plan changes the values.
        p.tasks[1].duration = Duration::days(6);
        crate::schedule(&mut p).unwrap();
        assert_eq!([shows(&p, 1, "text1"), shows(&p, 1, "number4")], ["Big", "25"]);
        // Fields that read each other in a circle cannot be worked out, and do no harm.
        p.properties.custom_fields = vec![
            field(FieldOwner::Task, "text1", "", "[Text2] & \"x\""),
            field(FieldOwner::Task, "text2", "", "[Text1] & \"y\""),
        ];
        crate::schedule(&mut p).unwrap();
        assert_eq!(shows(&p, 0, "text1"), ERROR);
    }

    #[test]
    fn a_summary_gets_a_value_only_when_asked() {
        let mut p = plan();
        p.tasks[1].outline_level = 2;
        p.tasks[1].predecessors.clear();
        let mut f = CustomField::named(FieldOwner::Task, "number1".parse().unwrap(), "");
        f.formula = Some("[Duration] / 480".into());
        p.properties.custom_fields = vec![f];
        crate::schedule(&mut p).unwrap();
        let key = "number1".parse().unwrap();
        // The value typed into the summary earlier goes: the field is the formula's now.
        assert_eq!(p.tasks[0].custom.get(&key), None);
        assert_eq!(p.tasks[1].custom.get(&key), Some(&CustomValue::Number(2.0)));
        p.properties.custom_fields[0].summary_formula = true;
        crate::schedule(&mut p).unwrap();
        assert_eq!(p.tasks[0].custom.get(&key), Some(&CustomValue::Number(2.0)));
    }
}
