use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gitrooter_watch::ChangeSet;
use slint::TimerMode;

use crate::windows::repository::ReloadKind;
use crate::windows::repository::worktrees::WorktreesState;
use crate::windows::repository::worktrees::rows::any_moved;

const PULSE_DURATION: Duration = Duration::from_millis(900);

impl WorktreesState {
    pub(super) fn find_moved_worktrees(&self) {
        let Some(controller) = self.controller.upgrade() else {
            return;
        };
        let folders: Vec<PathBuf> = self
            .entries
            .borrow()
            .iter()
            .filter(|entry| !entry.is_missing() && !entry.worktree.is_bare)
            .map(|entry| entry.worktree.path.clone())
            .collect();
        let weak = self.controller.clone();
        controller.workspace.spawn(
            move || any_moved(&folders),
            move |moved| {
                if let (true, Some(controller)) = (moved, weak.upgrade()) {
                    controller.reload(ReloadKind::Worktrees);
                }
            },
        );
    }

    pub(super) fn changed(&self, changes: &ChangeSet) {
        let known: HashSet<PathBuf> = self
            .entries
            .borrow()
            .iter()
            .map(|entry| entry.key.clone())
            .collect();
        let edited: HashSet<PathBuf> = changes
            .files_changed
            .iter()
            .chain(&changes.index_changed)
            .filter(|path| known.contains(*path))
            .cloned()
            .collect();
        let mut touched = edited.clone();
        touched.extend(
            changes
                .operation_changed
                .iter()
                .filter(|path| known.contains(*path))
                .cloned(),
        );
        if changes.refs_changed {
            self.refs_changed.set(true);
            self.urgent.borrow_mut().extend(touched.iter().cloned());
            if !changes.worktrees_changed
                && let Some(controller) = self.controller.upgrade()
            {
                controller.reload(ReloadKind::Worktrees);
            }
        } else if !touched.is_empty() {
            {
                let mut queue = self.queue.borrow_mut();
                for key in &touched {
                    queue.request_first(key.clone());
                }
            }
            self.pump();
        }
        if !edited.is_empty() {
            self.pulse(edited);
        }
        let selected = self.selected.borrow().clone();
        let selected_touched = selected.is_some_and(|key| touched.contains(&key));
        if selected_touched && !changes.refs_changed {
            self.request_diff(false);
            if !changes.operation_changed.is_empty() {
                self.request_commits(false);
            }
        }
    }

    fn pulse(&self, keys: HashSet<PathBuf>) {
        let until = Instant::now() + PULSE_DURATION;
        {
            let mut pulsing = self.pulsing.borrow_mut();
            for key in keys {
                pulsing.insert(key, until);
            }
        }
        self.refresh_rows();
        self.schedule_pulse_end();
    }

    fn schedule_pulse_end(&self) {
        let next = self.pulsing.borrow().values().min().copied();
        let Some(next) = next else {
            self.pulse_timer.stop();
            return;
        };
        let weak = self.this.clone();
        self.pulse_timer.start(
            TimerMode::SingleShot,
            next.saturating_duration_since(Instant::now()),
            move || {
                if let Some(state) = weak.upgrade() {
                    let now = Instant::now();
                    state.pulsing.borrow_mut().retain(|_, until| *until > now);
                    state.refresh_rows();
                    state.schedule_pulse_end();
                }
            },
        );
    }
}
