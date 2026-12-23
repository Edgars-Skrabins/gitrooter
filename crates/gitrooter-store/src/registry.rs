use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::document::{load_document, save_document};
use crate::location::{RepositoryLocation, locate_repository};
use crate::{Error, Loaded, Result, Settings, StorePaths};

const FORMER_REMOTE_URL: &str = "remote_url";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RepositoryPreferences {
    pub color: Option<usize>,
    pub account: Option<Uuid>,
    pub fetch_interval_minutes: Option<u32>,
    pub diff_context: Option<u32>,
    pub ignore_whitespace: Option<bool>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

impl RepositoryPreferences {
    pub fn apply(&self, settings: &mut Settings) {
        if let Some(minutes) = self.fetch_interval_minutes {
            settings.fetch_interval_minutes = minutes;
        }
        if let Some(lines) = self.diff_context {
            settings.default_diff_context = lines;
        }
        if let Some(ignore) = self.ignore_whitespace {
            settings.diff_ignore_whitespace = ignore;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepositoryEntry {
    pub id: Uuid,
    pub path: PathBuf,
    pub display_name: String,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub group_position: Option<usize>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub last_opened: Option<Timestamp>,
    #[serde(default)]
    pub trusted_programs: Vec<String>,
    #[serde(default)]
    pub preferences: RepositoryPreferences,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AddedRepository {
    New(RepositoryEntry),
    Existing(RepositoryEntry),
}

impl AddedRepository {
    pub fn entry(&self) -> &RepositoryEntry {
        match self {
            Self::New(entry) | Self::Existing(entry) => entry,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct RegistryDocument {
    repositories: Vec<RepositoryEntry>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RepositoryRegistry {
    file: PathBuf,
    document: RegistryDocument,
}

impl RepositoryRegistry {
    pub fn load(paths: &StorePaths) -> Result<Loaded<Self>> {
        let file = paths.repositories_file();
        let mut loaded = load_document::<RegistryDocument>(&file)?;
        let mut outdated = false;
        for entry in &mut loaded.value.repositories {
            outdated |= entry.extra.remove(FORMER_REMOTE_URL).is_some();
        }
        if outdated {
            save_document(&file, &loaded.value)?;
        }
        Ok(loaded.map(|document| Self { file, document }))
    }

    pub fn add(&mut self, path: &Path) -> Result<AddedRepository> {
        let location = locate_repository(path).map_err(|source| Error::Io {
            path: path.to_path_buf(),
            source,
        })?;
        if let Some(existing) = self.find_by_location(&location) {
            return Ok(AddedRepository::Existing(existing.clone()));
        }
        let entry = RepositoryEntry {
            id: Uuid::new_v4(),
            display_name: display_name(&location.root),
            path: location.root,
            group: None,
            group_position: None,
            pinned: false,
            last_opened: None,
            trusted_programs: Vec::new(),
            preferences: RepositoryPreferences::default(),
            extra: Map::new(),
        };
        let added = entry.clone();
        self.update(|document| {
            document.repositories.push(entry);
            Ok(())
        })?;
        Ok(AddedRepository::New(added))
    }

    pub fn relocate(&mut self, id: Uuid, path: &Path) -> Result<AddedRepository> {
        let location = locate_repository(path).map_err(|source| Error::Io {
            path: path.to_path_buf(),
            source,
        })?;
        if let Some(existing) = self
            .find_by_location(&location)
            .filter(|existing| existing.id != id)
        {
            return Ok(AddedRepository::Existing(existing.clone()));
        }
        self.update_entry(id, |entry| entry.path = location.root)?;
        let entry = self.get(id).cloned().ok_or(Error::RepositoryNotFound(id))?;
        Ok(AddedRepository::New(entry))
    }

    pub fn remove(&mut self, id: Uuid) -> Result<RepositoryEntry> {
        self.update(|document| {
            let index = document
                .repositories
                .iter()
                .position(|entry| entry.id == id)
                .ok_or(Error::RepositoryNotFound(id))?;
            Ok(document.repositories.remove(index))
        })
    }

    pub fn rename(&mut self, id: Uuid, display_name: &str) -> Result<()> {
        let display_name = display_name.trim().to_string();
        self.update_entry(id, |entry| entry.display_name = display_name)
    }

    pub fn set_group(&mut self, id: Uuid, group: Option<&str>) -> Result<()> {
        let group = group
            .map(str::trim)
            .filter(|group| !group.is_empty())
            .map(str::to_string);
        self.update_entry(id, |entry| {
            if entry.group != group {
                entry.group_position = None;
            }
            entry.group = group;
        })
    }

    pub fn group_members(&self, group: &str) -> Vec<&RepositoryEntry> {
        let mut members: Vec<&RepositoryEntry> = self
            .list()
            .into_iter()
            .filter(|entry| is_in_group(entry, group))
            .collect();
        members.sort_by_cached_key(|entry| {
            (
                entry.group_position.unwrap_or(usize::MAX),
                entry.display_name.to_lowercase(),
            )
        });
        members
    }

    pub fn move_in_group(&mut self, id: Uuid, neighbour: Uuid, after: bool) -> Result<()> {
        let Some(group) = self.get(id).and_then(|entry| entry.group.clone()) else {
            return Ok(());
        };
        let mut members: Vec<Uuid> = self
            .group_members(&group)
            .iter()
            .map(|entry| entry.id)
            .filter(|member| *member != id)
            .collect();
        if let Some(position) = members.iter().position(|member| *member == neighbour) {
            members.insert(position + usize::from(after), id);
            self.save_group(&group, &members)?;
        }
        Ok(())
    }

    pub fn save_group(&mut self, group: &str, members: &[Uuid]) -> Result<()> {
        let group = group.trim();
        self.update(|document| {
            for entry in &mut document.repositories {
                let position = members.iter().position(|id| *id == entry.id);
                if position.is_some() {
                    entry.group = Some(group.to_owned());
                    entry.group_position = position;
                } else if is_in_group(entry, group) {
                    entry.group = None;
                    entry.group_position = None;
                }
            }
            Ok(())
        })
    }

    pub fn set_pinned(&mut self, id: Uuid, pinned: bool) -> Result<()> {
        self.update_entry(id, |entry| entry.pinned = pinned)
    }

    pub fn trust_programs(&mut self, id: Uuid, programs: Vec<String>) -> Result<()> {
        self.update_entry(id, |entry| entry.trusted_programs = programs)
    }

    pub fn set_preferences(&mut self, id: Uuid, preferences: RepositoryPreferences) -> Result<()> {
        self.update_entry(id, |entry| entry.preferences = preferences)
    }

    pub fn touch_opened(&mut self, id: Uuid) -> Result<()> {
        let now = Timestamp::now();
        self.update_entry(id, |entry| entry.last_opened = Some(now))
    }

    pub fn list(&self) -> Vec<&RepositoryEntry> {
        let mut entries: Vec<&RepositoryEntry> = self.document.repositories.iter().collect();
        entries.sort_by(|left, right| compare_entries(left, right));
        entries
    }

    pub fn get(&self, id: Uuid) -> Option<&RepositoryEntry> {
        self.document
            .repositories
            .iter()
            .find(|entry| entry.id == id)
    }

    pub fn find_by_path(&self, path: &Path) -> Option<&RepositoryEntry> {
        match locate_repository(path) {
            Ok(location) => self.find_by_location(&location),
            Err(_) => self
                .document
                .repositories
                .iter()
                .find(|entry| entry.path == path),
        }
    }

    fn find_by_location(&self, location: &RepositoryLocation) -> Option<&RepositoryEntry> {
        self.document.repositories.iter().find(|entry| {
            if entry.path == location.root {
                return true;
            }
            let Ok(existing) = locate_repository(&entry.path) else {
                return false;
            };
            existing.root == location.root
                || (existing.common_dir.is_some() && existing.common_dir == location.common_dir)
        })
    }

    fn update_entry(&mut self, id: Uuid, change: impl FnOnce(&mut RepositoryEntry)) -> Result<()> {
        self.update(|document| {
            let entry = document
                .repositories
                .iter_mut()
                .find(|entry| entry.id == id)
                .ok_or(Error::RepositoryNotFound(id))?;
            change(entry);
            Ok(())
        })
    }

    fn update<T>(&mut self, change: impl FnOnce(&mut RegistryDocument) -> Result<T>) -> Result<T> {
        let mut document = self.document.clone();
        let output = change(&mut document)?;
        save_document(&self.file, &document)?;
        self.document = document;
        Ok(output)
    }
}

fn display_name(root: &Path) -> String {
    root.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string())
}

fn is_in_group(entry: &RepositoryEntry, group: &str) -> bool {
    entry
        .group
        .as_ref()
        .is_some_and(|own| own.to_lowercase() == group.to_lowercase())
}

fn compare_entries(left: &RepositoryEntry, right: &RepositoryEntry) -> Ordering {
    right
        .pinned
        .cmp(&left.pinned)
        .then_with(|| right.last_opened.cmp(&left.last_opened))
        .then_with(|| {
            left.display_name
                .to_lowercase()
                .cmp(&right.display_name.to_lowercase())
        })
        .then_with(|| left.path.cmp(&right.path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    struct Fixture {
        dir: TempDir,
        paths: StorePaths,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = TempDir::new().unwrap();
            let paths = StorePaths::new(dir.path().join("config"), dir.path().join("data"));
            Self { dir, paths }
        }

        fn repository(&self, name: &str) -> PathBuf {
            let path = self.dir.path().join("repos").join(name);
            fs::create_dir_all(path.join(".git").join("objects")).unwrap();
            fs::write(path.join(".git").join("HEAD"), "ref: refs/heads/main\n").unwrap();
            path
        }

        fn worktree(&self, main: &Path, name: &str) -> PathBuf {
            let admin = main.join(".git").join("worktrees").join(name);
            fs::create_dir_all(&admin).unwrap();
            fs::write(admin.join("commondir"), "../..\n").unwrap();
            let path = self.dir.path().join("worktrees").join(name);
            fs::create_dir_all(&path).unwrap();
            fs::write(
                path.join(".git"),
                format!("gitdir: {}\n", admin.to_string_lossy()),
            )
            .unwrap();
            path
        }

        fn registry(&self) -> RepositoryRegistry {
            RepositoryRegistry::load(&self.paths).unwrap().value
        }
    }

    fn at(hour: u32) -> Timestamp {
        format!("2026-01-01T{hour:02}:00:00Z").parse().unwrap()
    }

    fn names(registry: &RepositoryRegistry) -> Vec<&str> {
        registry
            .list()
            .into_iter()
            .map(|entry| entry.display_name.as_str())
            .collect()
    }

    #[test]
    fn add_creates_entry_with_folder_name() {
        let fixture = Fixture::new();
        let path = fixture.repository("alpha");
        let mut registry = fixture.registry();
        let added = registry.add(&path).unwrap();
        let AddedRepository::New(entry) = added else {
            panic!("expected a new entry");
        };
        assert_eq!(entry.display_name, "alpha");
        assert_eq!(entry.path, dunce::canonicalize(&path).unwrap());
        assert_eq!(entry.group, None);
        assert!(!entry.pinned);
        assert_eq!(entry.last_opened, None);
        assert_eq!(registry.get(entry.id), Some(&entry));
    }

    #[test]
    fn registry_round_trips() {
        let fixture = Fixture::new();
        let mut registry = fixture.registry();
        let id = registry
            .add(&fixture.repository("alpha"))
            .unwrap()
            .entry()
            .id;
        registry.add(&fixture.repository("beta")).unwrap();
        registry.rename(id, "Alpha Project").unwrap();
        registry.set_group(id, Some("work")).unwrap();
        registry.set_pinned(id, true).unwrap();
        registry.touch_opened(id).unwrap();
        let reloaded = fixture.registry();
        assert_eq!(reloaded, registry);
        let entry = reloaded.get(id).unwrap();
        assert_eq!(entry.display_name, "Alpha Project");
        assert_eq!(entry.group.as_deref(), Some("work"));
        assert!(entry.pinned);
        assert!(entry.last_opened.is_some());
    }

    #[test]
    fn add_deduplicates_by_path() {
        let fixture = Fixture::new();
        let path = fixture.repository("alpha");
        let mut registry = fixture.registry();
        let first = registry.add(&path).unwrap();
        let second = registry.add(&path.join(".")).unwrap();
        let third = registry.add(&path.join(".git").join("..")).unwrap();
        assert!(matches!(first, AddedRepository::New(_)));
        assert_eq!(second, AddedRepository::Existing(first.entry().clone()));
        assert_eq!(third, AddedRepository::Existing(first.entry().clone()));
        assert_eq!(registry.list().len(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn add_deduplicates_by_path_case_on_windows() {
        let fixture = Fixture::new();
        let path = fixture.repository("alpha");
        let mut registry = fixture.registry();
        registry.add(&path).unwrap();
        let upper = PathBuf::from(path.to_string_lossy().to_uppercase());
        let added = registry.add(&upper).unwrap();
        assert!(matches!(added, AddedRepository::Existing(_)));
    }

    #[test]
    fn linked_worktree_resolves_to_main_repository() {
        let fixture = Fixture::new();
        let main = fixture.repository("alpha");
        let worktree = fixture.worktree(&main, "feature");
        let mut registry = fixture.registry();
        let added = registry.add(&worktree).unwrap();
        assert!(matches!(added, AddedRepository::New(_)));
        assert_eq!(added.entry().path, dunce::canonicalize(&main).unwrap());
        assert_eq!(added.entry().display_name, "alpha");
        let again = registry.add(&main).unwrap();
        assert_eq!(again, AddedRepository::Existing(added.entry().clone()));
        assert_eq!(registry.find_by_path(&worktree), Some(added.entry()));
    }

    #[test]
    fn worktree_added_after_main_is_deduplicated() {
        let fixture = Fixture::new();
        let main = fixture.repository("alpha");
        let mut registry = fixture.registry();
        let added = registry.add(&main).unwrap();
        let worktree = fixture.worktree(&main, "feature");
        let again = registry.add(&worktree).unwrap();
        assert_eq!(again, AddedRepository::Existing(added.entry().clone()));
        assert_eq!(registry.list().len(), 1);
    }

    #[test]
    fn existing_worktree_entry_matches_main_repository() {
        let fixture = Fixture::new();
        let main = fixture.repository("alpha");
        let worktree = fixture.worktree(&main, "feature");
        let mut registry = fixture.registry();
        let id = registry.add(&main).unwrap().entry().id;
        registry.document.repositories[0].path = worktree.clone();
        let again = registry.add(&main).unwrap();
        assert!(matches!(again, AddedRepository::Existing(ref entry) if entry.id == id));
    }

    #[test]
    fn find_by_path_handles_missing_folders() {
        let fixture = Fixture::new();
        let path = fixture.repository("alpha");
        let mut registry = fixture.registry();
        let entry = registry.add(&path).unwrap().entry().clone();
        assert_eq!(registry.find_by_path(&path), Some(&entry));
        fs::remove_dir_all(&path).unwrap();
        assert_eq!(registry.find_by_path(&entry.path), Some(&entry));
        assert_eq!(
            registry.find_by_path(&fixture.dir.path().join("other")),
            None
        );
    }

    #[test]
    fn remove_deletes_entry() {
        let fixture = Fixture::new();
        let mut registry = fixture.registry();
        let entry = registry
            .add(&fixture.repository("alpha"))
            .unwrap()
            .entry()
            .clone();
        assert_eq!(registry.remove(entry.id).unwrap(), entry);
        assert!(registry.list().is_empty());
        assert!(fixture.registry().list().is_empty());
        assert!(matches!(
            registry.remove(entry.id),
            Err(Error::RepositoryNotFound(id)) if id == entry.id
        ));
    }

    #[test]
    fn addresses_saved_by_earlier_versions_are_removed() {
        let fixture = Fixture::new();
        let mut registry = fixture.registry();
        registry.add(&fixture.repository("alpha")).unwrap();
        let file = fixture.paths.repositories_file();
        let address = r#""pinned": false, "remote_url": "https://dana:secret@example.com/a.git""#;
        let earlier = std::fs::read_to_string(&file)
            .unwrap()
            .replace(r#""pinned": false"#, address);
        assert!(earlier.contains("secret"));
        std::fs::write(&file, earlier).unwrap();
        assert_eq!(fixture.registry(), registry);
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(!saved.contains("secret"));
        assert!(!saved.contains("remote_url"));
    }

    #[test]
    fn unknown_ids_are_rejected_without_changes() {
        let fixture = Fixture::new();
        let mut registry = fixture.registry();
        let missing = Uuid::new_v4();
        assert!(registry.rename(missing, "x").is_err());
        assert!(registry.set_group(missing, Some("g")).is_err());
        assert!(registry.set_pinned(missing, true).is_err());
        assert!(registry.touch_opened(missing).is_err());
        assert!(!fixture.paths.repositories_file().exists());
    }

    #[test]
    fn blank_group_clears_group() {
        let fixture = Fixture::new();
        let mut registry = fixture.registry();
        let id = registry
            .add(&fixture.repository("alpha"))
            .unwrap()
            .entry()
            .id;
        registry.set_group(id, Some("  team  ")).unwrap();
        assert_eq!(registry.get(id).unwrap().group.as_deref(), Some("team"));
        registry.set_group(id, Some("   ")).unwrap();
        assert_eq!(registry.get(id).unwrap().group, None);
        registry.set_group(id, Some("team")).unwrap();
        registry.set_group(id, None).unwrap();
        assert_eq!(registry.get(id).unwrap().group, None);
    }

    #[test]
    fn touch_opened_records_current_time() {
        let fixture = Fixture::new();
        let mut registry = fixture.registry();
        let id = registry
            .add(&fixture.repository("alpha"))
            .unwrap()
            .entry()
            .id;
        let before = Timestamp::now();
        registry.touch_opened(id).unwrap();
        let opened = registry.get(id).unwrap().last_opened.unwrap();
        assert!(opened >= before && opened <= Timestamp::now());
    }

    #[test]
    fn list_orders_pinned_then_last_opened_then_name() {
        let fixture = Fixture::new();
        let mut registry = fixture.registry();
        for name in ["delta", "alpha", "echo", "Bravo", "charlie"] {
            registry.add(&fixture.repository(name)).unwrap();
        }
        let set =
            |registry: &mut RepositoryRegistry, name: &str, pinned: bool, hour: Option<u32>| {
                let entry = registry
                    .document
                    .repositories
                    .iter_mut()
                    .find(|entry| entry.display_name == name)
                    .unwrap();
                entry.pinned = pinned;
                entry.last_opened = hour.map(at);
            };
        set(&mut registry, "delta", false, Some(9));
        set(&mut registry, "alpha", false, None);
        set(&mut registry, "echo", true, Some(1));
        set(&mut registry, "Bravo", false, None);
        set(&mut registry, "charlie", true, Some(5));
        assert_eq!(
            names(&registry),
            vec!["charlie", "echo", "delta", "alpha", "Bravo"]
        );
    }

    #[test]
    fn pinning_moves_entry_to_top() {
        let fixture = Fixture::new();
        let mut registry = fixture.registry();
        registry.add(&fixture.repository("alpha")).unwrap();
        let id = registry
            .add(&fixture.repository("beta"))
            .unwrap()
            .entry()
            .id;
        assert_eq!(names(&registry), vec!["alpha", "beta"]);
        registry.set_pinned(id, true).unwrap();
        assert_eq!(names(&registry), vec!["beta", "alpha"]);
        assert_eq!(names(&fixture.registry()), vec!["beta", "alpha"]);
    }

    #[test]
    fn unknown_fields_are_kept() {
        let fixture = Fixture::new();
        let path = fixture.repository("alpha");
        let canonical = dunce::canonicalize(&path).unwrap();
        let id = Uuid::new_v4();
        let content = serde_json::json!({
            "version": 1,
            "sort_mode": "custom",
            "repositories": [{
                "id": id,
                "path": canonical,
                "display_name": "alpha",
                "color": "teal"
            }]
        });
        fs::create_dir_all(fixture.paths.config_dir()).unwrap();
        fs::write(fixture.paths.repositories_file(), content.to_string()).unwrap();
        let mut registry = fixture.registry();
        assert!(!registry.get(id).unwrap().pinned);
        registry.set_pinned(id, true).unwrap();
        let raw: Value =
            serde_json::from_slice(&fs::read(fixture.paths.repositories_file()).unwrap()).unwrap();
        assert_eq!(raw["sort_mode"], "custom");
        assert_eq!(raw["repositories"][0]["color"], "teal");
        assert_eq!(raw["repositories"][0]["pinned"], true);
    }

    #[test]
    fn relocate_moves_entry_and_keeps_its_settings() {
        let fixture = Fixture::new();
        let old = fixture.repository("alpha");
        let mut registry = fixture.registry();
        let id = registry.add(&old).unwrap().entry().id;
        registry.set_pinned(id, true).unwrap();
        registry.set_group(id, Some("work")).unwrap();
        fs::remove_dir_all(&old).unwrap();
        let moved = fixture.repository("alpha-moved");
        let relocated = registry.relocate(id, &moved).unwrap();
        let AddedRepository::New(entry) = relocated else {
            panic!("expected the entry to move");
        };
        assert_eq!(entry.id, id);
        assert_eq!(entry.path, dunce::canonicalize(&moved).unwrap());
        assert!(entry.pinned);
        assert_eq!(entry.group.as_deref(), Some("work"));
        assert_eq!(fixture.registry().get(id), Some(&entry));
    }

    #[test]
    fn relocate_onto_another_entry_reports_it() {
        let fixture = Fixture::new();
        let mut registry = fixture.registry();
        let alpha = registry
            .add(&fixture.repository("alpha"))
            .unwrap()
            .entry()
            .clone();
        let beta_path = fixture.repository("beta");
        let beta = registry.add(&beta_path).unwrap().entry().clone();
        let relocated = registry.relocate(alpha.id, &beta_path).unwrap();
        assert_eq!(relocated, AddedRepository::Existing(beta));
        assert_eq!(registry.get(alpha.id), Some(&alpha));
    }

    #[test]
    fn relocate_unknown_id_fails() {
        let fixture = Fixture::new();
        let mut registry = fixture.registry();
        let missing = Uuid::new_v4();
        assert!(matches!(
            registry.relocate(missing, &fixture.repository("alpha")),
            Err(Error::RepositoryNotFound(id)) if id == missing
        ));
    }

    #[test]
    fn corrupt_file_recovers_to_empty_registry() {
        let fixture = Fixture::new();
        fs::create_dir_all(fixture.paths.config_dir()).unwrap();
        fs::write(
            fixture.paths.repositories_file(),
            r#"{"version":1,"repositories":[{"id":"not-a-uuid"}]}"#,
        )
        .unwrap();
        let loaded = RepositoryRegistry::load(&fixture.paths).unwrap();
        assert!(loaded.value.list().is_empty());
        assert!(loaded.recovered.unwrap().backup.is_file());
    }

    #[test]
    fn unreadable_entry_leaves_the_other_repositories() {
        let fixture = Fixture::new();
        let mut registry = fixture.registry();
        let kept = registry
            .add(&fixture.repository("alpha"))
            .unwrap()
            .entry()
            .clone();
        let file = fixture.paths.repositories_file();
        let mut raw: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        let entries = raw["repositories"].as_array_mut().unwrap();
        entries.insert(0, serde_json::json!({"id": "not-a-uuid"}));
        fs::write(&file, raw.to_string()).unwrap();
        let loaded = RepositoryRegistry::load(&fixture.paths).unwrap();
        assert_eq!(loaded.value.list(), [&kept]);
        assert_eq!(
            loaded.recovered.unwrap().unreadable,
            Some(vec!["repositories".to_string()])
        );
    }

    #[test]
    fn groups_keep_their_order() {
        let fixture = Fixture::new();
        let mut registry = fixture.registry();
        let ids: Vec<Uuid> = ["one", "two", "three"]
            .iter()
            .map(|name| registry.add(&fixture.repository(name)).unwrap().entry().id)
            .collect();
        let members = |registry: &RepositoryRegistry| -> Vec<Uuid> {
            registry
                .group_members("work")
                .iter()
                .map(|entry| entry.id)
                .collect()
        };
        registry.save_group(" Work ", &[ids[2], ids[0]]).unwrap();
        assert_eq!(members(&registry), [ids[2], ids[0]]);
        registry.set_group(ids[1], Some("Work")).unwrap();
        assert_eq!(members(&registry), [ids[2], ids[0], ids[1]]);
        registry.move_in_group(ids[1], ids[2], false).unwrap();
        assert_eq!(members(&registry), [ids[1], ids[2], ids[0]]);
        registry.move_in_group(ids[1], ids[2], true).unwrap();
        assert_eq!(members(&registry), [ids[2], ids[1], ids[0]]);
        registry.save_group("work", &[ids[1], ids[2]]).unwrap();
        let registry = fixture.registry();
        assert_eq!(members(&registry), [ids[1], ids[2]]);
        assert_eq!(registry.get(ids[0]).unwrap().group, None);
    }
}
