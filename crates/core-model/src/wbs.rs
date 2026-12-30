//! The WBS code mask: how the code of each task is made from its place in the outline.

use serde::{Deserialize, Serialize};

/// The ways one level of the code counts, and the signs that may follow a level.
pub const SEQUENCES: [&str; 4] = ["numbers", "upper", "lower", "characters"];
pub const SEPARATORS: [&str; 4] = [".", "-", "+", "/"];
/// The most levels a mask names, the longest a level's part is, and the longest prefix.
pub const MOST: (usize, u8, usize) = (10, 10, 30);

/// One level of the mask.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WbsLevel {
    /// "numbers" (1, 2, 3), "upper" (A, B, C), "lower" (a, b, c) or "characters" (typed by hand).
    pub sequence: String,
    /// How many signs the part has; 0 is as many as it needs.
    #[serde(default)]
    pub length: u8,
    /// What stands between this level's part and the next.
    pub separator: String,
}

/// The mask of a plan: what every code begins with, and its levels from the top of the outline down.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WbsCode {
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub levels: Vec<WbsLevel>,
}

impl WbsCode {
    /// Tidies the mask and says what is wrong with it, if anything.
    pub fn checked(mut self) -> Result<Self, String> {
        self.prefix = self.prefix.trim().to_string();
        if self.prefix.chars().count() > MOST.2 {
            return Err(format!("the prefix of the WBS code has at most {} letters", MOST.2));
        }
        if self.levels.len() > MOST.0 {
            return Err(format!("a WBS code mask has at most {} levels", MOST.0));
        }
        for l in &self.levels {
            if !SEQUENCES.contains(&l.sequence.as_str()) {
                return Err(format!("a level of the WBS code cannot count in '{}'", l.sequence));
            }
            if l.length > MOST.1 {
                return Err(format!("a level of the WBS code has at most {} signs", MOST.1));
            }
            if !SEPARATORS.contains(&l.separator.as_str()) {
                return Err("the levels of a WBS code are separated by . - + or /".into());
            }
        }
        Ok(self)
    }

    /// The code of a task from its place among its sisters at each level of the outline, top first.
    /// Levels below the mask count in numbers after a full stop.
    pub fn code(&self, place: &[u32]) -> String {
        let mut out = self.prefix.clone();
        for (i, n) in place.iter().enumerate() {
            match self.levels.get(i) {
                Some(l) => {
                    if i > 0 {
                        out.push_str(&self.levels[i - 1].separator);
                    }
                    out.push_str(&part(l, *n));
                }
                None => {
                    if i > 0 {
                        out.push_str(self.levels.get(i - 1).map_or(".", |l| l.separator.as_str()));
                    }
                    out.push_str(&n.to_string());
                }
            }
        }
        out
    }
}

/// The part of a code for the nth task of a level.
fn part(l: &WbsLevel, n: u32) -> String {
    let width = l.length as usize;
    let letters = |first: u8| {
        if width == 0 {
            // A to Z, then AA, AB and on.
            let (mut n, mut out) = (n.max(1), vec![]);
            while n > 0 {
                n -= 1;
                out.push((first + (n % 26) as u8) as char);
                n /= 26;
            }
            out.iter().rev().collect::<String>()
        } else {
            // A fixed width counts like digits: AA, AB to AZ, BA.
            let (mut n, mut out) = (n.max(1) - 1, vec![]);
            for _ in 0..width {
                out.push((first + (n % 26) as u8) as char);
                n /= 26;
            }
            out.iter().rev().collect::<String>()
        }
    };
    match l.sequence.as_str() {
        "upper" => letters(b'A'),
        "lower" => letters(b'a'),
        "characters" => "*".repeat(width.max(1)),
        _ => format!("{n:0width$}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(sequence: &str, length: u8, separator: &str) -> WbsLevel {
        WbsLevel { sequence: sequence.into(), length, separator: separator.into() }
    }

    #[test]
    fn a_mask_makes_the_code_of_each_level() {
        let mask = WbsCode { prefix: "HS-".into(), levels: vec![level("numbers", 2, "."), level("upper", 0, "-"), level("lower", 2, "/")] };
        assert_eq!(mask.code(&[3]), "HS-03");
        assert_eq!(mask.code(&[3, 1]), "HS-03.A");
        assert_eq!(mask.code(&[3, 27]), "HS-03.AA");
        assert_eq!(mask.code(&[3, 2, 28]), "HS-03.B-bb");
        // Below the mask the levels count in numbers.
        assert_eq!(mask.code(&[3, 2, 1, 4, 5]), "HS-03.B-aa/4.5");
        assert_eq!(WbsCode::default().code(&[1, 2, 3]), "1.2.3");
        assert_eq!(WbsCode { prefix: String::new(), levels: vec![level("characters", 3, "+")] }.code(&[2, 1]), "***+1");
    }

    #[test]
    fn a_mask_is_checked() {
        let bad = |l: WbsLevel| WbsCode { prefix: " X ".into(), levels: vec![l] }.checked();
        assert_eq!(bad(level("numbers", 0, ".")).unwrap().prefix, "X");
        assert!(bad(level("roman", 0, ".")).unwrap_err().contains("count in"));
        assert!(bad(level("numbers", 11, ".")).unwrap_err().contains("signs"));
        assert!(bad(level("numbers", 0, ":")).unwrap_err().contains("separated"));
    }
}
