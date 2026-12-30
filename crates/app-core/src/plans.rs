//! Several plans open at once: each is an [`App`] of its own, told apart by a number. The windows
//! say which plan they show with every call. Plan 1 is the one the program starts with.

use crate::pool::same_file;
use crate::{arg, App, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub struct Plans {
    data_dir: PathBuf,
    open: BTreeMap<u32, App>,
}

impl Plans {
    pub fn new(data_dir: PathBuf) -> Self {
        let open = BTreeMap::from([(1, App::new(data_dir.clone()))]);
        Self { data_dir, open }
    }

    /// The plan with a number, if it is open.
    pub fn plan(&self, number: u32) -> Option<&App> {
        self.open.get(&number)
    }

    /// The number of the plan that has a file open, if one has.
    fn holding(&self, path: &std::path::Path) -> Option<u32> {
        self.open.iter().find(|(_, a)| a.path.as_deref().is_some_and(|p| same_file(p, path))).map(|(n, _)| *n)
    }

    /// Runs a command on one plan. A plan that is asked for the first time begins blank.
    pub fn call(&mut self, plan: u32, cmd: &str, args: &Value) -> Result<Value> {
        let plan = plan.max(1);
        match cmd {
            // The plans that are open, for the windows to list.
            "plans" => {
                let list: Vec<Value> = self
                    .open
                    .iter()
                    .map(|(n, a)| json!({ "plan": n, "title": a.project.properties.title, "path": a.path, "dirty": a.dirty }))
                    .collect();
                return Ok(json!({ "plans": list }));
            }
            // Which plan has a file open: a file is open in one plan only.
            "planOf" => return Ok(json!({ "plan": self.holding(&arg::<PathBuf>(args, "path")?) })),
            // The last window on a plan has closed. The first plan stays, blank, for the next window.
            "closePlan" => {
                if let Some(app) = self.open.remove(&plan) {
                    app.drop_autosave(app.path.as_deref());
                }
                if plan == 1 {
                    self.open.insert(1, App::new(self.data_dir.clone()));
                }
                return Ok(json!({ "open": self.open.len() }));
            }
            "open" | "save" => {
                if let Some(path) = arg::<Option<PathBuf>>(args, "path")? {
                    if self.holding(&path).is_some_and(|other| other != plan) {
                        return Err(format!("{} is already open in another window", path.display()).into());
                    }
                }
            }
            _ => {}
        }
        let data = &self.data_dir;
        self.open
            .entry(plan)
            .or_insert_with(|| {
                let mut app = App::new(data.clone());
                app.plan = plan;
                app
            })
            .call(cmd, args)
    }
}
