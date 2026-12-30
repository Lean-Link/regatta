//! Drawings: shapes and text boxes laid over the Gantt chart, fixed to the timescale.

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

/// What can be drawn, in the order of the Drawing menu.
pub const KINDS: [&str; 7] = ["arrow", "arc", "oval", "polygon", "rectangle", "line", "text"];
/// The fewest and most corners of a polygon, and the thickest line in pixels.
pub const CORNERS: (usize, usize) = (3, 40);
pub const THICKEST: u8 = 6;
/// The most drawings a plan keeps, and the longest text of one.
pub const MOST: (usize, usize) = (200, 400);

/// One drawing. It runs from `start` to `finish` along the timescale and from `top` down by
/// `height` pixels, counted from the top of the first row; a line, arrow or arc goes from the first
/// corner to the opposite one, so its height may be negative.
///
/// A drawing that is fixed to a task moves with that task's bar: `anchor` is where the bar's
/// start (or its end, with `at_end`) was when the drawing was fixed, so the drawing lies as far
/// from the bar now as it did then, and `top` counts from the top of the task's row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Drawing {
    pub kind: String,
    pub start: NaiveDateTime,
    pub finish: NaiveDateTime,
    pub top: i32,
    pub height: i32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// The line's colour, `#rrggbb`; none is the usual one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// What a rectangle, oval or text box is filled with, `#rrggbb`; none leaves it open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// An arrow that points to its start instead of its end.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub back: bool,
    /// How thick the line is, in pixels; none is the usual thin line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u8>,
    /// The corners of a polygon, each in thousandths of the drawing's width and height.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<[u16; 2]>,
    /// The task the drawing is fixed to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<crate::Uid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<NaiveDateTime>,
    /// Fixed to the end of the task's bar instead of its beginning.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub at_end: bool,
}

/// Tidies a plan's drawings and says what is wrong with them, if anything.
pub fn checked(mut drawings: Vec<Drawing>) -> Result<Vec<Drawing>, String> {
    if drawings.len() > MOST.0 {
        return Err(format!("a plan keeps at most {} drawings", MOST.0));
    }
    for d in &mut drawings {
        if !KINDS.contains(&d.kind.as_str()) {
            return Err(format!("nothing can be drawn as '{}'", d.kind));
        }
        if d.finish < d.start {
            return Err("a drawing ends after it starts".into());
        }
        let line = d.kind == "line" || d.kind == "arrow" || d.kind == "arc";
        // Fixed to a task, it may lie above the task's row.
        let tops = if d.task.is_some() { -10_000..=10_000 } else { 0..=1_000_000 };
        if !tops.contains(&d.top) || d.height.abs() > 10_000 || (!line && d.height < 4) {
            return Err("a drawing has to lie on the chart".into());
        }
        if d.width.is_some_and(|w| !(1..=THICKEST).contains(&w)) {
            return Err(format!("a line is 1 to {THICKEST} pixels thick"));
        }
        if d.kind == "polygon" {
            if !(CORNERS.0..=CORNERS.1).contains(&d.points.len()) || d.points.iter().flatten().any(|v| *v > 1000) {
                return Err(format!("a polygon has {} to {} corners inside its frame", CORNERS.0, CORNERS.1));
            }
        } else {
            d.points.clear();
        }
        if d.task.is_some() != d.anchor.is_some() {
            return Err("a drawing fixed to a task says where the bar was".into());
        }
        d.at_end &= d.task.is_some();
        crate::style::color(&d.color)?;
        crate::style::color(&d.fill)?;
        d.text = d.text.trim().to_string();
        if d.text.chars().count() > MOST.1 {
            return Err(format!("the text of a drawing has at most {} letters", MOST.1));
        }
        // Only a text box holds words, and a line has nothing to fill.
        if d.kind != "text" {
            d.text.clear();
        }
        if line {
            d.fill = None;
        }
        d.back &= d.kind == "arrow";
    }
    Ok(drawings)
}
