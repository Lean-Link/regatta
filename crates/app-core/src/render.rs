//! Draws the Gantt chart as SVG or PDF from one list of shapes.

use crate::project_calendar;
use chrono::{Datelike, Duration as Span, NaiveDate, NaiveDateTime, Timelike};
use core_model::{LinkType, Project, Task};
use std::collections::HashMap;
use std::fmt::Write;

/// What the chart marks besides the bars themselves; the same switches as on screen.
#[derive(Debug, Clone, Copy, Default)]
pub struct Marks {
    pub critical: bool,
    pub baseline: bool,
}

type Rgb = (u8, u8, u8);
const INK: Rgb = (31, 41, 55);
const SOFT: Rgb = (107, 114, 128);
const GRID: Rgb = (221, 225, 230);
const HEAD: Rgb = (241, 243, 246);
const WEEKEND: Rgb = (246, 247, 249);
const BAR: Rgb = (91, 141, 201);
const DONE: Rgb = (38, 84, 145);
const CRITICAL: Rgb = (212, 88, 84);
const CRITICAL_DONE: Rgb = (143, 38, 36);
const BASELINE: Rgb = (168, 174, 183);

enum Shape {
    Rect(f64, f64, f64, f64, Rgb),
    Line(Vec<(f64, f64)>, f64, Rgb),
    Polygon(Vec<(f64, f64)>, Rgb),
    /// x, baseline y, size, bold, colour, text
    Text(f64, f64, f64, bool, Rgb, String),
}

struct Page {
    width: f64,
    height: f64,
    shapes: Vec<Shape>,
}

/// Advance widths of the standard Helvetica font for ' ' to '~', in thousandths of the size.
const WIDTHS: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556,
    556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667,
    611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500,
    222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
];

fn text_width(s: &str, size: f64, bold: bool) -> f64 {
    let units: f64 = s
        .chars()
        .map(|c| {
            let i = (c as usize).wrapping_sub(32);
            WIDTHS.get(i).map_or(580.0, |w| f64::from(*w))
        })
        .sum();
    units * size / 1000.0 * if bold { 1.07 } else { 1.0 }
}

fn fit(s: &str, size: f64, bold: bool, room: f64) -> String {
    if text_width(s, size, bold) <= room {
        return s.into();
    }
    let mut out = String::new();
    for c in s.chars() {
        out.push(c);
        if text_width(&out, size, bold) + size > room {
            out.pop();
            break;
        }
    }
    format!("{}...", out.trim_end())
}

const MARGIN: f64 = 28.0;
const ROW: f64 = 16.0;
const TITLE: f64 = 30.0;
const HEADER: f64 = 30.0;
/// Heading, width.
const COLUMNS: [(&str, f64); 5] =
    [("ID", 24.0), ("Task Name", 178.0), ("Duration", 50.0), ("Start", 52.0), ("Finish", 52.0)];

struct Scale {
    from: NaiveDateTime,
    x: f64,
    /// Points per day.
    day: f64,
    end: f64,
    /// Start and end of the normal working day, in minutes.
    hours: (f64, f64),
}

impl Scale {
    /// The working hours stretch over the whole day, so a one-day task fills its day.
    fn at(&self, t: NaiveDateTime) -> f64 {
        let days = (t.date() - self.from.date()).num_days() as f64;
        let minute = f64::from(t.hour() * 60 + t.minute());
        let part = (minute - self.hours.0) / (self.hours.1 - self.hours.0);
        self.x + (days + part.clamp(0.0, 1.0)) * self.day
    }
}

fn midnight(d: NaiveDate) -> NaiveDateTime {
    d.and_time(Default::default())
}

fn month_start(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

fn next_month(d: NaiveDate) -> NaiveDate {
    month_start(month_start(d) + Span::days(32))
}

/// The tasks on show: nothing under a collapsed summary.
fn visible(p: &Project) -> Vec<&Task> {
    let mut hidden_below = u32::MAX;
    p.tasks
        .iter()
        .filter(|t| {
            if t.outline_level > hidden_below {
                return false;
            }
            hidden_below = if t.collapsed && t.calc.summary { t.outline_level } else { u32::MAX };
            true
        })
        .collect()
}

fn pages(p: &Project, marks: Marks, width: f64, height: Option<f64>) -> Vec<Page> {
    let rows = visible(p);
    let per_page = height.map_or(rows.len().max(1), |h| {
        (((h - 2.0 * MARGIN - TITLE - HEADER) / ROW) as usize).max(1)
    });
    let count = rows.len().div_ceil(per_page).max(1);
    let left: f64 = MARGIN + COLUMNS.iter().map(|c| c.1).sum::<f64>();
    let dates = rows.iter().flat_map(|t| {
        let b = t.baseline(0).filter(|_| marks.baseline);
        [Some(t.calc.start), Some(t.calc.finish), b.map(|b| b.start), b.map(|b| b.finish)]
    });
    let dates: Vec<NaiveDateTime> = dates.flatten().collect();
    let first = dates.iter().min().copied().unwrap_or(p.properties.start).date() - Span::days(2);
    let last = dates.iter().max().copied().unwrap_or(p.properties.start).date() + Span::days(5);
    let days = (last - first).num_days().max(14) as f64;
    let end = width - MARGIN;
    let calendar = project_calendar(p);
    let hours = first
        .iter_days()
        .take(14)
        .map(|d| calendar.shifts(d))
        .find_map(|s| Some((f64::from(s.first()?.start), f64::from(s.last()?.end))))
        .unwrap_or((0.0, 1440.0));
    let scale = Scale { from: midnight(first), x: left, day: (end - left) / days, end, hours };
    let row_of: HashMap<u32, usize> = rows.iter().enumerate().map(|(i, t)| (t.uid, i)).collect();

    (0..count)
        .map(|n| {
            let slice = &rows[(n * per_page).min(rows.len())..((n + 1) * per_page).min(rows.len())];
            let bottom = MARGIN + TITLE + HEADER + slice.len() as f64 * ROW;
            let mut page = Page {
                width,
                height: height.unwrap_or(bottom + MARGIN),
                shapes: vec![],
            };
            let s = &mut page.shapes;
            s.push(Shape::Text(MARGIN, MARGIN + 13.0, 14.0, true, INK, p.properties.title.clone()));
            let start = rows.iter().map(|t| t.calc.start).min().unwrap_or(p.properties.start);
            let finish = rows.iter().map(|t| t.calc.finish).max().unwrap_or(start);
            let mut note = format!("{} to {}", start.format("%d %b %Y"), finish.format("%d %b %Y"));
            if count > 1 {
                let _ = write!(note, "   Page {} of {count}", n + 1);
            }
            let x = end - text_width(&note, 8.0, false);
            s.push(Shape::Text(x, MARGIN + 13.0, 8.0, false, SOFT, note));
            timescale(s, &scale, last, MARGIN + TITLE, bottom);
            table(s, p, slice, bottom);
            // Arrows between bars on this page, under the bars.
            let y = |i: usize| MARGIN + TITLE + HEADER + (i - n * per_page) as f64 * ROW + ROW / 2.0;
            for t in slice {
                for d in &t.predecessors {
                    let (Some(&a), Some(&b)) = (row_of.get(&d.predecessor), row_of.get(&t.uid))
                    else {
                        continue;
                    };
                    if a / per_page == n {
                        arrow(s, &scale, &rows[a].calc, &t.calc, d.kind, y(a), y(b));
                    }
                }
            }
            for (i, t) in slice.iter().enumerate() {
                bar(s, p, marks, &scale, t, MARGIN + TITLE + HEADER + i as f64 * ROW);
            }
            page
        })
        .collect()
}

fn timescale(s: &mut Vec<Shape>, k: &Scale, last: NaiveDate, top: f64, bottom: f64) {
    let first = k.from.date();
    s.push(Shape::Rect(k.x, top, k.end - k.x, HEADER, HEAD));
    let half = top + HEADER / 2.0;
    if k.day >= 2.0 {
        for d in first.iter_days().take_while(|d| *d < last) {
            if d.weekday().num_days_from_monday() >= 5 {
                let x = k.at(midnight(d));
                s.push(Shape::Rect(x, top + HEADER, k.day.min(k.end - x), bottom - top - HEADER, WEEKEND));
            }
        }
    }
    let mut label = |from: NaiveDate, to: NaiveDate, y: f64, text: String, full: bool| {
        let (a, b) = (k.at(midnight(from)).max(k.x), k.at(midnight(to)).min(k.end));
        if b <= a {
            return;
        }
        let y1 = if full { bottom } else { y + HEADER / 2.0 };
        s.push(Shape::Line(vec![(a, y), (a, y1)], 0.4, GRID));
        if text_width(&text, 7.0, false) + 4.0 < b - a {
            s.push(Shape::Text(a + 3.0, y + 10.5, 7.0, false, INK, text));
        }
    };
    let mut m = month_start(first);
    let quarters = k.day * 30.0 < 26.0;
    while m < last {
        let to = next_month(m);
        if quarters {
            if (m.month0()).is_multiple_of(3) || m <= first {
                let q = m.month0() / 3 + 1;
                let mut to = to;
                while !to.month0().is_multiple_of(3) {
                    to = next_month(to);
                }
                label(m, to, half, format!("Q{q}"), true);
            }
            if m.month() == 1 || m <= first {
                let to = NaiveDate::from_ymd_opt(m.year() + 1, 1, 1).unwrap_or(last);
                label(m, to, top, m.year().to_string(), false);
            }
        } else {
            label(m, to, top, m.format("%B %Y").to_string(), false);
        }
        m = to;
    }
    if !quarters {
        let mut w = first - Span::days(i64::from(first.weekday().num_days_from_monday()));
        while w < last {
            label(w, w + Span::days(7), half, w.format("%d").to_string(), true);
            w += Span::days(7);
        }
    }
    s.push(Shape::Line(vec![(k.x, half), (k.end, half)], 0.4, GRID));
}

fn table(s: &mut Vec<Shape>, p: &Project, rows: &[&Task], bottom: f64) {
    let top = MARGIN + TITLE;
    let mut x = MARGIN;
    let width: f64 = COLUMNS.iter().map(|c| c.1).sum();
    s.push(Shape::Rect(MARGIN, top, width, HEADER, HEAD));
    for (c, (title, w)) in COLUMNS.iter().enumerate() {
        s.push(Shape::Text(x + 3.0, top + HEADER - 7.0, 7.5, true, INK, (*title).into()));
        for (i, t) in rows.iter().enumerate() {
            let y = top + HEADER + i as f64 * ROW + 11.0;
            let bold = t.calc.summary;
            let indent = if c == 1 { f64::from(t.outline_level - 1) * 8.0 } else { 0.0 };
            let text = match c {
                0 => t.calc.id.to_string(),
                1 => t.name.clone(),
                2 if bold => core_model::duration::format_amount(
                    t.calc.duration,
                    core_model::TimeUnit::Day,
                    false,
                    &p.properties.time,
                ),
                2 => t.duration.format(&p.properties.time),
                3 => t.calc.start.format("%d-%m-%y").to_string(),
                _ => t.calc.finish.format("%d-%m-%y").to_string(),
            };
            let text = fit(&text, 7.5, bold, w - 6.0 - indent);
            let colour = if t.active { INK } else { BASELINE };
            s.push(Shape::Text(x + 3.0 + indent, y, 7.5, bold, colour, text));
        }
        s.push(Shape::Line(vec![(x, top), (x, bottom)], 0.4, GRID));
        x += w;
    }
    for i in 0..=rows.len() {
        let y = top + HEADER + i as f64 * ROW;
        s.push(Shape::Line(vec![(MARGIN, y), (x, y)], 0.4, GRID));
    }
}

fn bar(s: &mut Vec<Shape>, p: &Project, marks: Marks, k: &Scale, t: &Task, y: f64) {
    let c = &t.calc;
    let (a, b) = (k.at(c.start), k.at(c.finish));
    let mid = y + ROW / 2.0;
    if let Some(base) = t.baseline(0).filter(|_| marks.baseline) {
        let (from, to) = (k.at(base.start), k.at(base.finish));
        s.push(Shape::Rect(from, y + ROW - 4.5, (to - from).max(1.0), 2.5, BASELINE));
    }
    let mut label = p.format_resources(t.uid);
    let mut end = b;
    if c.summary {
        let h = y + 4.0;
        s.push(Shape::Rect(a, h, (b - a).max(2.0), 3.5, INK));
        for (x, inward) in [(a, 4.0), (b, -4.0)] {
            s.push(Shape::Polygon(vec![(x, h), (x + inward, h + 3.5), (x, h + 8.0)], INK));
        }
        label.clear();
    } else if c.milestone {
        let r = 4.6;
        s.push(Shape::Polygon(vec![(a, mid - r), (a + r, mid), (a, mid + r), (a - r, mid)], INK));
        label = c.finish.format("%d-%m").to_string();
        end = a + r;
    } else {
        let (fill, dark) = match (t.active, c.critical && marks.critical) {
            (false, _) => (GRID, BASELINE),
            (_, true) => (CRITICAL, CRITICAL_DONE),
            _ => (BAR, DONE),
        };
        // A split task is drawn part by part, with a thin line over each break.
        let parts: Vec<(f64, f64)> =
            t.parts().iter().map(|x| (k.at(x.start), (k.at(x.finish) - k.at(x.start)).max(1.0))).collect();
        let mut done = parts.iter().map(|x| x.1).sum::<f64>() * c.percent_complete / 100.0;
        for (i, &(x, w)) in parts.iter().enumerate() {
            if i > 0 {
                let from = parts[i - 1].0 + parts[i - 1].1;
                s.push(Shape::Line(vec![(from, mid), (x, mid)], 0.6, fill));
            }
            s.push(Shape::Rect(x, y + 3.5, w, ROW - 8.5, fill));
            if done > 0.0 {
                s.push(Shape::Rect(x, y + 6.0, done.min(w), ROW - 13.5, dark));
                done -= w;
            }
        }
    }
    if !label.is_empty() {
        let room = k.end - end - 5.0;
        if room > 24.0 {
            let text = fit(&label, 6.5, false, room);
            s.push(Shape::Text(end + 4.0, mid + 2.3, 6.5, false, SOFT, text));
        }
    }
}

fn arrow(
    s: &mut Vec<Shape>,
    k: &Scale,
    from: &core_model::TaskCalc,
    to: &core_model::TaskCalc,
    kind: LinkType,
    y0: f64,
    y1: f64,
) {
    let (leave_end, enter_start) = match kind {
        LinkType::Fs => (true, true),
        LinkType::Ss => (false, true),
        LinkType::Ff => (true, false),
        LinkType::Sf => (false, false),
    };
    let x0 = k.at(if leave_end { from.finish } else { from.start });
    let x1 = k.at(if enter_start { to.start } else { to.finish });
    let out = if leave_end { x0 + 4.0 } else { x0 - 4.0 };
    let head = if enter_start { x1 - 1.0 } else { x1 + 1.0 };
    let side = if enter_start { -4.0 } else { 4.0 };
    let direct = if enter_start { head + side >= out } else { head + side <= out };
    let mut points = vec![(x0, y0), (out, y0)];
    if direct {
        points.push((out, y1));
    } else {
        let lane = if y1 > y0 { y1 - ROW / 2.0 } else { y1 + ROW / 2.0 };
        points.extend([(out, lane), (head + side, lane), (head + side, y1)]);
    }
    points.push((head, y1));
    s.push(Shape::Line(points, 0.6, SOFT));
    s.push(Shape::Polygon(
        vec![(head, y1), (head + side * 0.8, y1 - 2.0), (head + side * 0.8, y1 + 2.0)],
        SOFT,
    ));
}

fn hex((r, g, b): Rgb) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// One tall page with every visible task.
pub fn gantt_svg(p: &Project, marks: Marks) -> String {
    let page = pages(p, marks, 1120.0, None).remove(0);
    let (w, h) = (page.width, page.height);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\" font-family=\"Helvetica, Arial, sans-serif\">\n<rect width=\"{w}\" height=\"{h}\" fill=\"#ffffff\"/>\n"
    );
    let list = |points: &[(f64, f64)]| {
        points.iter().map(|(x, y)| format!("{x:.2},{y:.2}")).collect::<Vec<_>>().join(" ")
    };
    for s in &page.shapes {
        let _ = match s {
            Shape::Rect(x, y, w, h, c) => writeln!(
                out,
                "<rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"{}\"/>",
                w.max(0.0),
                h.max(0.0),
                hex(*c)
            ),
            Shape::Line(points, w, c) => writeln!(
                out,
                "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{w}\"/>",
                list(points),
                hex(*c)
            ),
            Shape::Polygon(points, c) => {
                writeln!(out, "<polygon points=\"{}\" fill=\"{}\"/>", list(points), hex(*c))
            }
            Shape::Text(x, y, size, bold, c, text) => {
                let text = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                let text: String = text.chars().filter(|c| !c.is_control()).collect();
                let weight = if *bold { " font-weight=\"bold\"" } else { "" };
                writeln!(
                    out,
                    "<text x=\"{x:.2}\" y=\"{y:.2}\" font-size=\"{size}\"{weight} fill=\"{}\">{text}</text>",
                    hex(*c)
                )
            }
        };
    }
    out.push_str("</svg>\n");
    out
}

/// Encodes text for the PDF standard fonts (Windows Latin); other characters become `?`.
fn pdf_text(s: &str) -> Vec<u8> {
    let mut out = vec![b'('];
    for c in s.chars() {
        let b = match c {
            '(' | ')' | '\\' => {
                out.push(b'\\');
                c as u8
            }
            ' '..='~' | '\u{a0}'..='\u{ff}' => c as u32 as u8,
            '€' => 0x80,
            '…' => 0x85,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '–' => 0x96,
            '—' => 0x97,
            _ => b'?',
        };
        out.push(b);
    }
    out.push(b')');
    out
}

/// A4 landscape pages.
pub fn gantt_pdf(p: &Project, marks: Marks) -> Vec<u8> {
    let pages = pages(p, marks, 841.89, Some(595.28));
    let mut objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        vec![],
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    ];
    let mut kids = String::new();
    for page in &pages {
        let h = page.height;
        let mut body: Vec<u8> = vec![];
        let rgb = |(r, g, b): Rgb, op: &str| {
            let f = |v: u8| f64::from(v) / 255.0;
            format!("{:.3} {:.3} {:.3} {op}\n", f(r), f(g), f(b))
        };
        let path = |points: &[(f64, f64)]| {
            points
                .iter()
                .enumerate()
                .map(|(i, (x, y))| format!("{x:.2} {:.2} {}\n", h - y, if i == 0 { "m" } else { "l" }))
                .collect::<String>()
        };
        for s in &page.shapes {
            match s {
                Shape::Rect(x, y, w, hh, c) => {
                    body.extend(rgb(*c, "rg").bytes());
                    body.extend(format!("{x:.2} {:.2} {w:.2} {hh:.2} re f\n", h - y - hh).bytes());
                }
                Shape::Line(points, w, c) => {
                    body.extend(rgb(*c, "RG").bytes());
                    body.extend(format!("{w} w\n{}S\n", path(points)).bytes());
                }
                Shape::Polygon(points, c) => {
                    body.extend(rgb(*c, "rg").bytes());
                    body.extend(format!("{}f\n", path(points)).bytes());
                }
                Shape::Text(x, y, size, bold, c, text) => {
                    body.extend(rgb(*c, "rg").bytes());
                    let font = if *bold { "F2" } else { "F1" };
                    body.extend(format!("BT /{font} {size} Tf {x:.2} {:.2} Td ", h - y).bytes());
                    body.extend(pdf_text(text));
                    body.extend(b" Tj ET\n");
                }
            }
        }
        let id = objects.len() + 1;
        let _ = write!(kids, "{id} 0 R ");
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {h}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
                page.width,
                id + 1
            )
            .into_bytes(),
        );
        let mut stream = format!("<< /Length {} >>\nstream\n", body.len()).into_bytes();
        stream.extend(body);
        stream.extend(b"\nendstream");
        objects.push(stream);
    }
    objects[1] = format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()).into_bytes();

    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = vec![];
    for (i, o) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for o in offsets {
        out.extend(format!("{o:010} 00000 n \n").bytes());
    }
    let size = objects.len() + 1;
    out.extend(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").bytes(),
    );
    out
}
