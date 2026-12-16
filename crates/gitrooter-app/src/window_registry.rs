use std::collections::BTreeMap;

use uuid::Uuid;

#[derive(Debug)]
pub struct WindowRegistry<L, R> {
    launcher: Option<L>,
    repositories: BTreeMap<Uuid, R>,
}

impl<L, R> Default for WindowRegistry<L, R> {
    fn default() -> Self {
        Self {
            launcher: None,
            repositories: BTreeMap::new(),
        }
    }
}

impl<L, R> WindowRegistry<L, R> {
    pub fn launcher(&self) -> Option<&L> {
        self.launcher.as_ref()
    }

    pub fn set_launcher(&mut self, launcher: L) {
        self.launcher = Some(launcher);
    }

    pub fn take_launcher(&mut self) -> Option<L> {
        self.launcher.take()
    }

    pub fn repository(&self, id: Uuid) -> Option<&R> {
        self.repositories.get(&id)
    }

    pub fn insert_repository(&mut self, id: Uuid, repository: R) {
        self.repositories.insert(id, repository);
    }

    pub fn remove_repository(&mut self, id: Uuid) -> Option<R> {
        self.repositories.remove(&id)
    }

    pub fn repositories(&self) -> impl Iterator<Item = (Uuid, &R)> {
        self.repositories.iter().map(|(id, window)| (*id, window))
    }

    pub fn is_empty(&self) -> bool {
        self.launcher.is_none() && self.repositories.is_empty()
    }

    pub fn clear(&mut self) -> (Option<L>, Vec<R>) {
        let repositories = std::mem::take(&mut self.repositories);
        (self.launcher.take(), repositories.into_values().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Registry = WindowRegistry<&'static str, &'static str>;

    #[test]
    fn a_new_registry_is_empty() {
        let registry = Registry::default();
        assert!(registry.is_empty());
        assert!(registry.launcher().is_none());
    }

    #[test]
    fn closing_the_launcher_keeps_repository_windows_open() {
        let mut registry = Registry::default();
        let id = Uuid::new_v4();
        registry.set_launcher("launcher");
        registry.insert_repository(id, "repository");
        assert_eq!(registry.take_launcher(), Some("launcher"));
        assert!(!registry.is_empty());
        assert_eq!(registry.repository(id), Some(&"repository"));
    }

    #[test]
    fn registry_is_empty_once_every_window_is_closed() {
        let mut registry = Registry::default();
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        registry.set_launcher("launcher");
        registry.insert_repository(first, "first");
        registry.insert_repository(second, "second");
        registry.remove_repository(first);
        registry.take_launcher();
        assert!(!registry.is_empty());
        assert_eq!(registry.remove_repository(second), Some("second"));
        assert!(registry.is_empty());
    }

    #[test]
    fn removing_an_unknown_repository_changes_nothing() {
        let mut registry = Registry::default();
        registry.set_launcher("launcher");
        assert_eq!(registry.remove_repository(Uuid::new_v4()), None);
        assert!(!registry.is_empty());
    }

    #[test]
    fn repositories_are_tracked_by_id() {
        let mut registry = Registry::default();
        let id = Uuid::new_v4();
        registry.insert_repository(id, "first");
        registry.insert_repository(id, "replacement");
        let open: Vec<_> = registry.repositories().collect();
        assert_eq!(open, vec![(id, &"replacement")]);
    }

    #[test]
    fn clear_returns_every_window() {
        let mut registry = Registry::default();
        registry.set_launcher("launcher");
        registry.insert_repository(Uuid::new_v4(), "repository");
        let (launcher, repositories) = registry.clear();
        assert_eq!(launcher, Some("launcher"));
        assert_eq!(repositories, vec!["repository"]);
        assert!(registry.is_empty());
    }
}
