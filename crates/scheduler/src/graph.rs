//! The dependency network between tasks, with summary links expanded to their leaves.

use crate::cpm::ScheduleError;
use core_model::{Dependency, Project, TaskMode, Uid};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Edge {
    /// Index of the predecessor as written (may be a summary).
    pub from: usize,
    /// Index of the leaf that has to wait.
    pub to: usize,
    pub link: Dependency,
    /// Not so if it is on a summary scheduled by hand, or above one: what is under that does not wait for it.
    pub holds: bool,
}

pub(crate) struct Graph {
    pub parents: Vec<Option<usize>>,
    pub summary: Vec<bool>,
    /// Takes part in scheduling: the task and all its parents are active.
    pub live: Vec<bool>,
    /// The nearest summary that is scheduled by hand, of a task under one or that is one itself.
    pub by_hand: Vec<Option<usize>>,
    pub edges: Vec<Edge>,
    /// Edge indexes by waiting leaf.
    pub incoming: Vec<Vec<usize>>,
    /// Edge indexes by predecessor as written.
    pub outgoing: Vec<Vec<usize>>,
    /// Every task after everything it depends on; summaries after their children.
    pub order: Vec<usize>,
}

impl Graph {
    pub fn build(p: &Project) -> Result<Self, ScheduleError> {
        let n = p.tasks.len();
        let parents = p.parents();
        let summary: Vec<bool> = (0..n).map(|i| p.is_summary(i)).collect();
        let mut live = vec![true; n];
        for i in 0..n {
            live[i] = p.tasks[i].active && parents[i].is_none_or(|q| live[q]);
        }
        let mut by_hand = vec![None; n];
        for i in 0..n {
            let t = &p.tasks[i];
            let own = summary[i] && t.mode == TaskMode::Manual && t.manual_start.is_some();
            by_hand[i] = if own { Some(i) } else { parents[i].and_then(|q| by_hand[q]) };
        }
        let index: HashMap<Uid, usize> =
            p.tasks.iter().enumerate().map(|(i, t)| (t.uid, i)).collect();
        let mut edges = vec![];
        for (i, t) in p.tasks.iter().enumerate().filter(|(i, _)| live[*i]) {
            for link in &t.predecessors {
                let from =
                    *index.get(&link.predecessor).ok_or(ScheduleError::UnknownTask(link.predecessor))?;
                if !live[from] {
                    continue;
                }
                for to in p.subtree(i).filter(|&k| !summary[k] && live[k]) {
                    edges.push(Edge { from, to, link: *link, holds: by_hand[to].is_none_or(|m| m < i) });
                }
            }
        }
        let mut incoming = vec![vec![]; n];
        let mut outgoing = vec![vec![]; n];
        for (e, edge) in edges.iter().enumerate() {
            if edge.holds {
                incoming[edge.to].push(e);
            }
            outgoing[edge.from].push(e);
        }
        let mut g = Self { parents, summary, live, by_hand, edges, incoming, outgoing, order: vec![] };
        g.order = g.sort(p)?;
        Ok(g)
    }

    /// Whether it is a summary that keeps the dates it was given.
    pub fn keeps_dates(&self, i: usize) -> bool {
        self.by_hand[i] == Some(i)
    }

    fn next(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.outgoing[i].iter().map(|&e| self.edges[e].to).chain(self.parents[i])
    }

    /// Kahn's algorithm; whatever is left over contains a cycle.
    fn sort(&self, p: &Project) -> Result<Vec<usize>, ScheduleError> {
        let n = self.parents.len();
        let mut waiting = vec![0usize; n];
        for i in 0..n {
            for k in self.next(i) {
                waiting[k] += 1;
            }
        }
        let mut order: Vec<usize> = (0..n).filter(|&i| waiting[i] == 0).collect();
        let mut head = 0;
        while head < order.len() {
            let i = order[head];
            head += 1;
            for k in self.next(i) {
                waiting[k] -= 1;
                if waiting[k] == 0 {
                    order.push(k);
                }
            }
        }
        if order.len() == n {
            return Ok(order);
        }
        // Every leftover task has a leftover predecessor, so walking backwards must repeat.
        let mut previous = vec![usize::MAX; n];
        for i in (0..n).filter(|&i| waiting[i] > 0) {
            for k in self.next(i) {
                previous[k] = i;
            }
        }
        let mut at = (0..n).find(|&i| waiting[i] > 0).unwrap_or(0);
        let mut seen = vec![false; n];
        while !seen[at] {
            seen[at] = true;
            at = previous[at];
        }
        let start = at;
        let mut path = vec![start];
        at = previous[at];
        while at != start {
            path.push(at);
            at = previous[at];
        }
        path.push(start);
        path.reverse();
        Err(ScheduleError::Cycle {
            path: path.iter().map(|&i| (p.tasks[i].uid, p.tasks[i].name.clone())).collect(),
        })
    }
}
