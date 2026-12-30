//! What the UI receives after each command.

use crate::App;
use core_model::Uid;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

impl App {
    /// The state, with only the tasks that changed since the last call.
    pub(crate) fn view(&mut self) -> Value {
        let p = &self.project;
        let ids = p.row_numbers();
        let mut names: HashMap<Uid, Vec<&core_model::Assignment>> = HashMap::new();
        for a in &p.assignments {
            names.entry(a.task_uid).or_default().push(a);
        }
        let all = self.sent.is_empty();
        let changed: Vec<_> =
            p.tasks.iter().filter(|t| self.sent.get(&t.uid) != Some(*t)).collect();
        // Row numbers in the links and names shift whenever rows or resources change, so the
        // texts are always sent; they are short.
        let rows: Vec<_> = p
            .tasks
            .iter()
            .map(|t| {
                let resources =
                    if names.contains_key(&t.uid) { p.format_resources(t.uid) } else { String::new() };
                json!([t.uid, p.format_links(t, &ids), resources])
            })
            .collect();
        // Working out the overallocations can only fail where scheduling already has.
        let over: BTreeSet<Uid> = scheduler::overallocations(p)
            .unwrap_or_default()
            .iter()
            .map(|o| o.resource)
            .collect();
        let view = json!({
            "overallocated": over,
            "full": all,
            "rows": rows,
            "tasks": changed,
            "properties": p.properties,
            "calendars": p.calendars,
            "resources": p.resources,
            "assignments": p.assignments,
            "start": self.report.start,
            "finish": self.report.finish,
            "warnings": self.report.warnings,
            "path": self.path,
            "dirty": self.dirty,
            "undo": self.history.undo_label(),
            "redo": self.history.redo_label(),
            "status": Self::status(p),
        });
        self.sent = p.tasks.iter().map(|t| (t.uid, t.clone())).collect();
        view
    }
}
