use gitrooter_watch::ChangeSet;

use crate::windows::repository::diff_panes::DiffEvent;
use crate::windows::repository::reload::ReloadKind;

pub trait RepositoryView {
    fn start(&self) {}

    fn on_shown(&self) {}

    fn on_reloaded(&self, _kind: ReloadKind) {}

    fn on_change(&self, _changes: &ChangeSet) {}

    fn on_focus(&self) {}

    fn on_diff(&self, _event: DiffEvent) {}
}
