//! Macros: a named list of commands that was recorded once and can be run again. A step is a
//! command of the program with what it was given; the rows it works on are kept by their place
//! (counted from the selected row, or by row number), not by a task's own number.

use serde::{Deserialize, Serialize};

/// One recorded step: a command, what it was given, and what the step is called in the undo list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MacroStep {
    pub cmd: String,
    pub args: serde_json::Value,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Macro {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The letter that runs it together with Ctrl, or nothing.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// Rows were recorded counted from the selected row, not by their row number.
    pub relative: bool,
    pub steps: Vec<MacroStep>,
}

/// The most macros a plan keeps and steps a macro has.
pub const MOST: (usize, usize) = (50, 500);
/// The letters the program uses with Ctrl itself.
pub const TAKEN: &str = "abcdfinorsuvxyz";

/// Commands a macro never runs: those that read or write files, change which plan is open, step
/// through the undo list, or belong to macros themselves. A macro comes with a plan's file, so what
/// it may do stays inside the plan.
pub fn allowed(cmd: &str) -> bool {
    !matches!(
        cmd,
        "open" | "new" | "save" | "peek" | "export" | "exportReportData" | "autosave" | "recovery" | "recover"
            | "discardRecovery" | "undo" | "redo" | "insertSubproject" | "updateSubprojects" | "linkOutside"
            | "sharePool" | "refreshPool" | "unsharePool" | "dropSharer" | "setMacros" | "macroBegin" | "macroEnd"
            | "macroStep" | "plans" | "planOf" | "closePlan" | "state" | ""
    )
}

/// Tidies a plan's macros and says what is wrong with them, if anything.
pub fn checked(mut macros: Vec<Macro>) -> Result<Vec<Macro>, String> {
    if macros.len() > MOST.0 {
        return Err(format!("a plan keeps at most {} macros", MOST.0));
    }
    for m in &mut macros {
        m.name = m.name.trim().to_string();
        m.key = m.key.trim().to_lowercase();
        m.description = m.description.trim().to_string();
        // As Microsoft Project asks: a letter first, then letters, digits and underscores.
        let mut letters = m.name.chars();
        let good = letters.next().is_some_and(char::is_alphabetic) && letters.all(|c| c.is_alphanumeric() || c == '_');
        if !good || m.name.chars().count() > 60 {
            return Err(format!("'{}' is not a macro name: begin with a letter and use letters, digits and underscores, at most 60", m.name));
        }
        if m.description.chars().count() > 400 {
            return Err("a macro's description has at most 400 characters".into());
        }
        if !m.key.is_empty() && !(m.key.len() == 1 && m.key.chars().all(|c| c.is_ascii_lowercase())) {
            return Err(format!("the shortcut key of {} has to be one letter", m.name));
        }
        if !m.key.is_empty() && TAKEN.contains(&m.key) {
            return Err(format!("Ctrl+{} is already used by the program", m.key.to_uppercase()));
        }
        if m.steps.len() > MOST.1 {
            return Err(format!("a macro has at most {} steps", MOST.1));
        }
        if let Some(step) = m.steps.iter().find(|s| s.cmd != "$ui" && !allowed(&s.cmd)) {
            return Err(format!("a macro cannot hold the step '{}'", step.cmd));
        }
    }
    for (i, m) in macros.iter().enumerate() {
        if macros[..i].iter().any(|o| o.name.eq_ignore_ascii_case(&m.name)) {
            return Err(format!("there are two macros called {}", m.name));
        }
        if !m.key.is_empty() && macros[..i].iter().any(|o| o.key == m.key) {
            return Err(format!("Ctrl+{} runs two macros", m.key.to_uppercase()));
        }
    }
    Ok(macros)
}
