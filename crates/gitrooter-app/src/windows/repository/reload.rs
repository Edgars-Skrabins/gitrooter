use std::cell::{Cell, RefCell};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ReloadKind {
    Info,
    Branches,
    Remotes,
    Tags,
    Stashes,
    Status,
    Worktrees,
}

impl ReloadKind {
    pub const ALL: [ReloadKind; 7] = [
        ReloadKind::Info,
        ReloadKind::Branches,
        ReloadKind::Remotes,
        ReloadKind::Tags,
        ReloadKind::Stashes,
        ReloadKind::Status,
        ReloadKind::Worktrees,
    ];

    fn bit(self) -> u8 {
        1 << self as u8
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReloadSet(u8);

impl ReloadSet {
    pub fn all() -> ReloadSet {
        ReloadKind::ALL.into_iter().collect()
    }

    pub fn insert(&mut self, kind: ReloadKind) {
        self.0 |= kind.bit();
    }

    pub fn remove(&mut self, kind: ReloadKind) {
        self.0 &= !kind.bit();
    }

    pub fn contains(&self, kind: ReloadKind) -> bool {
        self.0 & kind.bit() != 0
    }

    pub fn is_empty(&self) -> bool {
        self.0 == 0
    }

    pub fn iter(&self) -> impl Iterator<Item = ReloadKind> + '_ {
        ReloadKind::ALL
            .into_iter()
            .filter(|kind| self.contains(*kind))
    }
}

impl FromIterator<ReloadKind> for ReloadSet {
    fn from_iter<I: IntoIterator<Item = ReloadKind>>(kinds: I) -> ReloadSet {
        let mut set = ReloadSet::default();
        for kind in kinds {
            set.insert(kind);
        }
        set
    }
}

#[derive(Debug, Default)]
pub struct ReloadScheduler {
    running: ReloadSet,
    pending: ReloadSet,
}

impl ReloadScheduler {
    pub fn request(&mut self, kind: ReloadKind) -> bool {
        if self.running.contains(kind) {
            self.pending.insert(kind);
            false
        } else {
            self.running.insert(kind);
            true
        }
    }

    pub fn finish(&mut self, kind: ReloadKind) -> bool {
        if self.pending.contains(kind) {
            self.pending.remove(kind);
            true
        } else {
            self.running.remove(kind);
            false
        }
    }
}

#[derive(Debug, Default)]
pub struct Reloads {
    scheduler: RefCell<ReloadScheduler>,
    loaded: Cell<ReloadSet>,
    failed: Cell<ReloadSet>,
}

impl Reloads {
    pub fn request(&self, kind: ReloadKind) -> bool {
        self.scheduler.borrow_mut().request(kind)
    }

    pub fn finish(&self, kind: ReloadKind) -> bool {
        self.scheduler.borrow_mut().finish(kind)
    }

    pub fn first_load(&self, kind: ReloadKind) -> Option<ReloadSet> {
        let mut loaded = self.loaded.get();
        if loaded.contains(kind) {
            return None;
        }
        loaded.insert(kind);
        self.loaded.set(loaded);
        Some(loaded)
    }

    pub fn failed(&self, kind: ReloadKind) -> bool {
        let mut failed = self.failed.get();
        let first = failed.is_empty();
        failed.insert(kind);
        self.failed.set(failed);
        first
    }

    pub fn recovered(&self, kind: ReloadKind) -> bool {
        let mut failed = self.failed.get();
        let known = failed.contains(kind);
        failed.remove(kind);
        self.failed.set(failed);
        known && failed.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_hold_each_kind_once() {
        let mut set: ReloadSet = [ReloadKind::Status, ReloadKind::Tags, ReloadKind::Status]
            .into_iter()
            .collect();
        assert_eq!(
            set.iter().collect::<Vec<_>>(),
            [ReloadKind::Tags, ReloadKind::Status]
        );
        set.remove(ReloadKind::Tags);
        assert!(!set.contains(ReloadKind::Tags));
        assert_eq!(ReloadSet::all().iter().count(), ReloadKind::ALL.len());
        assert!(ReloadSet::default().is_empty());
    }

    #[test]
    fn an_idle_kind_starts_at_once() {
        let mut scheduler = ReloadScheduler::default();
        assert!(scheduler.request(ReloadKind::Status));
        assert!(!scheduler.finish(ReloadKind::Status));
    }

    #[test]
    fn requests_during_a_reload_coalesce_into_one_rerun() {
        let mut scheduler = ReloadScheduler::default();
        assert!(scheduler.request(ReloadKind::Branches));
        assert!(!scheduler.request(ReloadKind::Branches));
        assert!(!scheduler.request(ReloadKind::Branches));
        assert!(!scheduler.request(ReloadKind::Branches));
        assert!(scheduler.finish(ReloadKind::Branches));
        assert!(!scheduler.request(ReloadKind::Branches));
        assert!(scheduler.finish(ReloadKind::Branches));
        assert!(!scheduler.finish(ReloadKind::Branches));
        assert!(scheduler.request(ReloadKind::Branches));
    }

    #[test]
    fn failures_are_reported_once_until_everything_recovered() {
        let reloads = Reloads::default();
        assert!(reloads.failed(ReloadKind::Status));
        assert!(!reloads.failed(ReloadKind::Tags));
        assert!(!reloads.recovered(ReloadKind::Status));
        assert!(!reloads.recovered(ReloadKind::Status));
        assert!(reloads.recovered(ReloadKind::Tags));
        assert!(reloads.failed(ReloadKind::Tags));
    }

    #[test]
    fn kinds_are_scheduled_independently() {
        let mut scheduler = ReloadScheduler::default();
        assert!(scheduler.request(ReloadKind::Status));
        assert!(scheduler.request(ReloadKind::Worktrees));
        assert!(!scheduler.request(ReloadKind::Status));
        assert!(!scheduler.finish(ReloadKind::Worktrees));
        assert!(scheduler.finish(ReloadKind::Status));
        assert!(!scheduler.finish(ReloadKind::Status));
    }
}
