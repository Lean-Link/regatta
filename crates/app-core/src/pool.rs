//! The resource pool: one plan file whose resources other plans share.
//!
//! A sharing plan keeps copies of the pool's resources, matched by name. When it is saved it
//! tells the pool which of them it has given work and when; when it is opened or refreshed it
//! reads what the other sharing plans have told the pool, and that work counts here toward who
//! has too much to do.

use crate::{arg, team::live_leaves, App, Result};
use chrono::{Local, NaiveDateTime, Timelike};
use core_model::command::Snapshot;
use core_model::{Command, OutsideWork, PoolLink, Project, Resource, SharedWork, Sharer, Uid};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// The names of a plan's resources, the way they are matched between files.
pub(crate) fn names(p: &Project) -> HashSet<String> {
    p.resources.iter().map(|r| key(&r.name)).collect()
}

fn now() -> NaiveDateTime {
    let t = Local::now().naive_local();
    t.with_nanosecond(0).unwrap_or(t)
}

pub(crate) fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// The pool's file: where the link says, or a file of that name next to the plan, so that a
/// folder with both can be moved. The name is what follows the last slash of either kind: a link
/// that Microsoft Project wrote is a Windows path, also where this program runs on Linux or macOS.
pub(crate) fn find(link: &str, own: Option<&Path>) -> Option<PathBuf> {
    let path = PathBuf::from(link);
    if path.is_file() {
        return Some(path);
    }
    let name = link.rsplit(['\\', '/']).next().filter(|n| !n.is_empty())?;
    let beside = own?.parent()?.join(name);
    beside.is_file().then_some(beside)
}

fn load(path: &Path) -> Result<Project> {
    let pool = storage::load(path)?;
    if pool.properties.pool.is_some() {
        return Err("that plan shares its resources from a pool itself, so it cannot be one".into());
    }
    Ok(pool)
}

/// Saves a pool that was read from `path` back to it, with what else is in that file.
fn store(pool: &Project, path: &Path) -> Result<()> {
    Ok(storage::save(pool, storage::origin(path)?.as_ref(), path)?)
}

/// `to` with everything a pool says about a resource taken from `from`. Its uid, calendar and
/// custom fields are each file's own.
fn described(mut to: Resource, from: &Resource) -> Resource {
    to.kind = from.kind;
    to.initials.clone_from(&from.initials);
    to.group.clone_from(&from.group);
    to.code.clone_from(&from.code);
    to.email.clone_from(&from.email);
    to.material_label.clone_from(&from.material_label);
    to.max_units = from.max_units;
    to.rate_tables.clone_from(&from.rate_tables);
    to.accrue_at = from.accrue_at;
    to.notes.clone_from(&from.notes);
    to
}

/// What reading the pool changes in this plan: its resource list becomes the pool's, in the
/// pool's order (described the pool's way when the pool's word counts), followed by the
/// resources only this plan has; and the work of the other plans is taken in. Nothing when the
/// pool says nothing new.
fn merge(p: &mut Project, pool: &Project, mut link: PoolLink) -> Vec<Command> {
    let mut commands = vec![];
    let mut list: Vec<Resource> = vec![];
    let mut matched: HashSet<Uid> = HashSet::new();
    for r in &pool.resources {
        let local = p.resources.iter().find(|l| key(&l.name) == key(&r.name) && !matched.contains(&l.uid));
        match local {
            Some(local) => {
                matched.insert(local.uid);
                list.push(if link.pool_wins { described(local.clone(), r) } else { local.clone() });
            }
            None => list.push(described(Resource::new(p.alloc_uid(), &r.name, r.kind), r)),
        }
    }
    list.extend(p.resources.iter().filter(|l| !matched.contains(&l.uid)).cloned());
    let uids: Vec<(String, Uid)> = list.iter().map(|r| (key(&r.name), r.uid)).collect();
    if list != p.resources {
        commands.push(Command::Restore {
            snapshot: Box::new(Snapshot { resources: Some(list), ..Default::default() }),
        });
    }
    link.outside = pool
        .properties
        .sharers
        .iter()
        .filter(|s| s.id != link.id)
        .flat_map(|s| s.work.iter().map(move |w| (s, w)))
        .filter_map(|(s, w)| {
            let resource = uids.iter().find(|(name, _)| *name == key(&w.resource))?.1;
            Some(OutsideWork {
                resource,
                project: s.title.clone(),
                task: w.task.clone(),
                start: w.start,
                finish: w.finish,
                units: w.units,
            })
        })
        .collect();
    let old = p.properties.pool.as_ref();
    let unchanged = old.is_some_and(|o| {
        o.path == link.path && o.id == link.id && o.pool_wins == link.pool_wins && o.outside == link.outside
    });
    if !unchanged || !commands.is_empty() {
        link.refreshed = Some(now());
        let mut properties = p.properties.clone();
        properties.pool = Some(link);
        commands.push(Command::SetProperties { properties: Box::new(properties) });
    }
    commands
}

/// Writes into the pool what a sharing plan has to tell it: resources the pool does not have,
/// how the plan describes the others (when the plan's word counts), and its work.
fn tell(p: &Project, own: &Path, link: &PoolLink, pool: &mut Project) {
    for r in &p.resources {
        match pool.resources.iter_mut().find(|slot| key(&slot.name) == key(&r.name)) {
            Some(slot) if !link.pool_wins => *slot = described(slot.clone(), r),
            Some(_) => {}
            None => {
                let uid = pool.alloc_uid();
                pool.resources.push(described(Resource::new(uid, &r.name, r.kind), r));
            }
        }
    }
    let mut work = vec![];
    for t in live_leaves(p).into_iter().filter(|t| t.percent_complete < 100.0) {
        for a in p.assignments_of(t.uid).filter(|a| a.units > 0.0) {
            let Some(r) = p.resource(a.resource_uid).filter(|r| r.is_work()) else { continue };
            // Each person's own stretches: leveling may have made one of them begin later.
            let parts = scheduler::assignment_parts(p, t, a).unwrap_or_else(|_| t.parts());
            for part in parts.into_iter().filter(|x| x.finish > x.start) {
                work.push(SharedWork {
                    resource: r.name.clone(),
                    task: t.name.clone(),
                    start: part.start,
                    finish: part.finish,
                    units: a.units,
                });
            }
        }
    }
    pool.properties.sharers.retain(|s| s.id != link.id);
    pool.properties.sharers.push(Sharer {
        id: link.id.clone(),
        title: p.properties.title.clone(),
        path: Some(own.display().to_string()),
        updated: now(),
        work,
    });
}

impl App {
    fn link(&self) -> Result<PoolLink> {
        Ok(self.project.properties.pool.clone().ok_or("this plan does not share resources from a pool")?)
    }

    /// What the window is told after a change to the sharing.
    fn pool_view(&mut self, pool: &Project, changed: bool) -> Value {
        let mut view = self.view();
        view["pool"] = json!({
            "resources": pool.resources.len(),
            "plans": pool.properties.sharers.len(),
            "changed": changed,
        });
        view
    }

    /// Makes `path` this plan's resource pool: its resources come in, and the work the other
    /// sharing plans have given them counts here from now on.
    pub(crate) fn share_pool(&mut self, args: &Value) -> Result<Value> {
        let path: PathBuf = arg(args, "path")?;
        let pool_wins = arg::<Option<bool>>(args, "poolWins")?.unwrap_or(true);
        if !self.project.properties.sharers.is_empty() {
            return Err("other plans share this plan's resources, so it cannot share from a pool itself".into());
        }
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("regatta")) {
            return Err("a resource pool is a Regatta file (.regatta)".into());
        }
        if self.path.as_deref().is_some_and(|own| same_file(own, &path)) {
            return Err("a plan cannot be its own resource pool".into());
        }
        let pool = load(&path)?;
        let text = path.display().to_string();
        // Linking to the same pool again keeps the name the pool knows this plan by.
        let old = self.project.properties.pool.as_ref().filter(|l| same_file(Path::new(&l.path), &path));
        let id = old.map_or_else(|| format!("{:x}-{:x}", Local::now().timestamp_micros(), std::process::id()), |l| l.id.clone());
        let link = PoolLink { path: text, id, pool_wins, refreshed: None, outside: vec![] };
        let commands = merge(&mut self.project, &pool, link);
        let changed = !commands.is_empty();
        if changed {
            self.execute("Share resources", Command::Batch { commands })?;
        }
        Ok(self.pool_view(&pool, changed))
    }

    /// Reads the pool again.
    pub(crate) fn refresh_pool(&mut self) -> Result<Value> {
        let link = self.link()?;
        let path = find(&link.path, self.path.as_deref())
            .ok_or_else(|| format!("the resource pool {} was not found", link.path))?;
        let pool = load(&path)?;
        let commands = merge(&mut self.project, &pool, link);
        let changed = !commands.is_empty();
        if changed {
            self.execute("Refresh resource pool", Command::Batch { commands })?;
        }
        Ok(self.pool_view(&pool, changed))
    }

    /// Goes back to the plan's own resources: it keeps those it has given work and those the
    /// pool does not have, and the pool forgets this plan.
    pub(crate) fn unshare_pool(&mut self) -> Result<Value> {
        let link = self.link()?;
        // A pool that is gone has nothing to forget, and nothing is known to be only its own.
        let pool = find(&link.path, self.path.as_deref()).and_then(|path| Some((load(&path).ok()?, path)));
        let mut commands = vec![];
        if let Some((pool, _)) = &pool {
            let p = &self.project;
            let theirs = names(pool);
            let used: HashSet<Uid> = p.assignments.iter().map(|a| a.resource_uid).collect();
            let kept: Vec<Resource> =
                p.resources.iter().filter(|r| used.contains(&r.uid) || !theirs.contains(&key(&r.name))).cloned().collect();
            if kept.len() != p.resources.len() {
                commands.push(Command::Restore {
                    snapshot: Box::new(Snapshot { resources: Some(kept), ..Default::default() }),
                });
            }
        }
        let mut properties = self.project.properties.clone();
        properties.pool = None;
        commands.push(Command::SetProperties { properties: Box::new(properties) });
        self.execute("Use own resources", Command::Batch { commands })?;
        if let Some((mut pool, path)) = pool {
            pool.properties.sharers.retain(|s| s.id != link.id);
            store(&pool, &path)?;
        }
        Ok(self.view())
    }

    /// In a pool: forgets a plan that shares from it, and its work with it.
    pub(crate) fn drop_sharer(&mut self, id: &str) -> Result<Value> {
        let mut properties = self.project.properties.clone();
        properties.sharers.retain(|s| s.id != id);
        if properties.sharers.len() == self.project.properties.sharers.len() {
            return Err("that plan does not share from this one".into());
        }
        self.execute("Remove sharing plan", Command::SetProperties { properties: Box::new(properties) })?;
        self.dropped.push(id.to_string());
        Ok(self.view())
    }

    /// After a plan that shares resources is opened: what the pool says now. Nothing is marked
    /// as changed, because nothing of the plan's own is.
    pub(crate) fn refresh_on_open(&mut self) -> Option<String> {
        let link = self.project.properties.pool.clone()?;
        let stale = "The work of the other plans is shown as it was last read.";
        let Some(path) = find(&link.path, self.path.as_deref()) else {
            return Some(format!("The resource pool {} was not found. {stale}", link.path));
        };
        let read = (|| -> Result<()> {
            let pool = load(&path)?;
            for c in merge(&mut self.project, &pool, link) {
                c.apply(&mut self.project)?;
            }
            self.report = scheduler::schedule(&mut self.project)?;
            self.seen = names(&self.project);
            Ok(())
        })();
        read.err().map(|e| format!("The resource pool could not be read: {e}. {stale}"))
    }

    /// After a plan that shares resources is saved: tells the pool. What went wrong is the
    /// answer; the plan itself is saved either way.
    pub(crate) fn publish(&self, own: &Path) -> Option<String> {
        let link = self.project.properties.pool.as_ref()?;
        let Some(path) = find(&link.path, Some(own)) else {
            return Some(format!(
                "The resource pool {} was not found, so it does not know this plan's work yet.",
                link.path
            ));
        };
        let told = (|| -> Result<()> {
            let mut pool = load(&path)?;
            tell(&self.project, own, link, &mut pool);
            store(&pool, &path)
        })();
        told.err().map(|e| format!("The resource pool could not be updated: {e}"))
    }

    /// Before a pool is saved over its own file: takes in what sharing plans wrote into that
    /// file while it was open here, so saving does not throw their word away.
    pub(crate) fn reconcile(&mut self, path: &Path) {
        if !self.path.as_deref().is_some_and(|own| same_file(own, path)) {
            return;
        }
        let Ok(disk) = storage::load(path) else { return };
        if disk.properties.sharers.is_empty() {
            return;
        }
        for s in disk.properties.sharers {
            if self.dropped.contains(&s.id) {
                continue;
            }
            let mine = &mut self.project.properties.sharers;
            match mine.iter_mut().find(|m| m.id == s.id) {
                Some(m) if s.updated > m.updated => *m = s,
                Some(_) => {}
                None => mine.push(s),
            }
        }
        let have = names(&self.project);
        for r in disk.resources {
            if !have.contains(&key(&r.name)) && !self.seen.contains(&key(&r.name)) {
                let uid = self.project.alloc_uid();
                self.project.resources.push(described(Resource::new(uid, &r.name, r.kind), &r));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::find;

    /// A link that Microsoft Project wrote is a Windows path, on Linux and macOS too.
    #[test]
    fn a_plan_named_by_a_windows_path_is_found_beside_this_one() {
        let d = tempfile::tempdir().unwrap();
        let own = d.path().join("own.mpp");
        let pool = d.path().join("pool.mpp");
        std::fs::write(&pool, b"").unwrap();
        for link in [r"C:\Users\Somebody\Plans\pool.mpp", "/home/somebody/plans/pool.mpp", "pool.mpp"] {
            assert_eq!(find(link, Some(&own)), Some(pool.clone()), "{link}");
        }
        assert_eq!(find(r"C:\Users\Somebody\Plans\other.mpp", Some(&own)), None);
        assert_eq!(find(r"C:\Users\Somebody\Plans\", Some(&own)), None);
        assert_eq!(find(r"C:\Users\Somebody\Plans\pool.mpp", None), None);
    }
}
