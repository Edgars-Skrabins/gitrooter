use std::collections::HashMap;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use gitrooter_store::RepositoryEntry;
use uuid::Uuid;

use crate::path_display::middle_truncate;
use crate::relative_time::relative_time;

const PINNED_HEADER: &str = "Pinned";
const UNGROUPED_HEADER: &str = "Other";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositorySummary {
    pub id: Uuid,
    pub name: String,
    pub path: PathBuf,
    pub group: Option<String>,
    pub pinned: bool,
    pub last_opened: Option<DateTime<Utc>>,
}

impl From<&RepositoryEntry> for RepositorySummary {
    fn from(entry: &RepositoryEntry) -> Self {
        Self {
            id: entry.id,
            name: entry.display_name.clone(),
            path: entry.path.clone(),
            group: entry.group.clone(),
            pinned: entry.pinned,
            last_opened: entry.last_opened,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryDetails {
    pub branch: Option<String>,
    pub worktrees: usize,
    pub missing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepositoryRow {
    Header(String),
    Item(RepositoryItem),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryItem {
    pub id: Uuid,
    pub name: String,
    pub path: String,
    pub short_path: String,
    pub group: Option<String>,
    pub pinned: bool,
    pub opened: String,
    pub details: Option<RepositoryDetails>,
}

pub fn matches_query(repository: &RepositorySummary, query: &str) -> bool {
    let haystack = format!(
        "{}\n{}\n{}",
        repository.name,
        repository.path.display(),
        repository.group.as_deref().unwrap_or_default()
    )
    .to_lowercase();
    query
        .split_whitespace()
        .all(|term| haystack.contains(&term.to_lowercase()))
}

pub fn repository_rows(
    repositories: &[RepositorySummary],
    details: &HashMap<Uuid, RepositoryDetails>,
    query: &str,
    path_chars: usize,
    now: DateTime<Utc>,
) -> Vec<RepositoryRow> {
    let matching: Vec<&RepositorySummary> = repositories
        .iter()
        .filter(|repository| matches_query(repository, query))
        .collect();
    let sections = sections(&matching);
    let headed = sections.len() > 1 || sections.iter().any(|(title, _)| title.is_some());
    let mut rows = Vec::with_capacity(matching.len() + sections.len());
    for (title, members) in sections {
        if headed {
            rows.push(RepositoryRow::Header(
                title.unwrap_or_else(|| UNGROUPED_HEADER.to_string()),
            ));
        }
        rows.extend(
            members
                .into_iter()
                .map(|repository| RepositoryRow::Item(item(repository, details, path_chars, now))),
        );
    }
    rows
}

fn sections<'a>(
    repositories: &[&'a RepositorySummary],
) -> Vec<(Option<String>, Vec<&'a RepositorySummary>)> {
    let pinned: Vec<&RepositorySummary> = repositories
        .iter()
        .copied()
        .filter(|repository| repository.pinned)
        .collect();
    let mut groups: Vec<(String, Vec<&RepositorySummary>)> = Vec::new();
    let mut ungrouped = Vec::new();
    for repository in repositories.iter().copied().filter(|r| !r.pinned) {
        match repository.group.as_deref() {
            Some(group) => match groups
                .iter_mut()
                .find(|(name, _)| name.to_lowercase() == group.to_lowercase())
            {
                Some((_, members)) => members.push(repository),
                None => groups.push((group.to_string(), vec![repository])),
            },
            None => ungrouped.push(repository),
        }
    }
    groups.sort_by_key(|(name, _)| name.to_lowercase());
    let mut sections = Vec::new();
    if !pinned.is_empty() {
        sections.push((Some(PINNED_HEADER.to_string()), pinned));
    }
    sections.extend(
        groups
            .into_iter()
            .map(|(name, members)| (Some(name), members)),
    );
    if !ungrouped.is_empty() {
        sections.push((None, ungrouped));
    }
    sections
}

fn item(
    repository: &RepositorySummary,
    details: &HashMap<Uuid, RepositoryDetails>,
    path_chars: usize,
    now: DateTime<Utc>,
) -> RepositoryItem {
    let path = repository.path.display().to_string();
    RepositoryItem {
        id: repository.id,
        name: repository.name.clone(),
        short_path: middle_truncate(&path, path_chars),
        path,
        group: repository.group.clone(),
        pinned: repository.pinned,
        opened: opened_label(repository.last_opened, now),
        details: details.get(&repository.id).cloned(),
    }
}

fn opened_label(then: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
    then.map_or_else(
        || "never".to_owned(),
        |then| relative_time(now.timestamp(), then.timestamp()),
    )
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, TimeZone};

    use super::*;

    const PATH_CHARS: usize = 48;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, 15, 12, 0, 0).unwrap()
    }

    fn repository(name: &str, group: Option<&str>, pinned: bool) -> RepositorySummary {
        RepositorySummary {
            id: Uuid::new_v4(),
            name: name.to_string(),
            path: PathBuf::from(format!("D:\\repos\\{name}")),
            group: group.map(str::to_string),
            pinned,
            last_opened: None,
        }
    }

    fn labels(rows: &[RepositoryRow]) -> Vec<String> {
        rows.iter()
            .map(|row| match row {
                RepositoryRow::Header(title) => format!("# {title}"),
                RepositoryRow::Item(item) => item.name.clone(),
            })
            .collect()
    }

    #[test]
    fn ungrouped_lists_have_no_headers() {
        let repositories = [
            repository("alpha", None, false),
            repository("beta", None, false),
        ];
        let rows = repository_rows(&repositories, &HashMap::new(), "", PATH_CHARS, now());
        assert_eq!(labels(&rows), vec!["alpha", "beta"]);
    }

    #[test]
    fn pinned_come_first_then_groups_by_name_then_the_rest() {
        let repositories = [
            repository("alpha", None, false),
            repository("beta", Some("work"), false),
            repository("gamma", Some("Agents"), true),
            repository("delta", Some("agents"), false),
            repository("epsilon", None, true),
            repository("zeta", Some("Work"), false),
        ];
        let rows = repository_rows(&repositories, &HashMap::new(), "", PATH_CHARS, now());
        assert_eq!(
            labels(&rows),
            vec![
                "# Pinned", "gamma", "epsilon", "# agents", "delta", "# work", "beta", "zeta",
                "# Other", "alpha",
            ]
        );
    }

    #[test]
    fn search_matches_name_path_and_group_case_insensitively() {
        let mut tools = repository("tools", Some("Infra"), false);
        tools.path = PathBuf::from("C:\\work\\Toolbox");
        let repositories = [
            repository("GitRooter", None, false),
            tools,
            repository("notes", None, false),
        ];
        let search = |query: &str| {
            labels(&repository_rows(
                &repositories,
                &HashMap::new(),
                query,
                PATH_CHARS,
                now(),
            ))
        };
        assert_eq!(search("rooter"), vec!["GitRooter"]);
        assert_eq!(search("toolbox"), vec!["# Infra", "tools"]);
        assert_eq!(search("infra"), vec!["# Infra", "tools"]);
        assert_eq!(search("  NOTES "), vec!["notes"]);
        assert_eq!(search("repos git"), vec!["GitRooter"]);
        assert!(search("missing").is_empty());
    }

    #[test]
    fn items_carry_details_labels_and_short_paths() {
        let mut alpha = repository("alpha", None, false);
        alpha.path = PathBuf::from(format!("D:\\{}\\alpha", "nested".repeat(20)));
        alpha.last_opened = Some(now() - Duration::days(1));
        let details = HashMap::from([(
            alpha.id,
            RepositoryDetails {
                branch: Some("main".to_string()),
                worktrees: 3,
                missing: false,
            },
        )]);
        let rows = repository_rows(&[alpha.clone()], &details, "", PATH_CHARS, now());
        let RepositoryRow::Item(item) = &rows[0] else {
            panic!("expected an item");
        };
        assert_eq!(item.opened, "yesterday");
        assert_eq!(item.path, alpha.path.display().to_string());
        assert_eq!(item.short_path.chars().count(), PATH_CHARS);
        assert!(item.short_path.ends_with("\\alpha"));
        assert_eq!(item.details, details.get(&alpha.id).cloned());
    }
}
