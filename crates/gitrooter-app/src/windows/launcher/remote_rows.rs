use chrono::{DateTime, Utc};
use gitrooter_github::RemoteRepository;

use crate::relative_time::relative_time;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteRow {
    pub index: usize,
    pub full_name: String,
    pub description: String,
    pub language: String,
    pub updated: String,
    pub is_private: bool,
    pub is_fork: bool,
}

pub fn matches_remote(repository: &RemoteRepository, query: &str) -> bool {
    let haystack = format!(
        "{}\n{}\n{}",
        repository.full_name,
        repository.description.as_deref().unwrap_or_default(),
        repository.language.as_deref().unwrap_or_default()
    )
    .to_lowercase();
    query
        .split_whitespace()
        .all(|term| haystack.contains(&term.to_lowercase()))
}

pub fn remote_rows(
    repositories: &[RemoteRepository],
    query: &str,
    now: DateTime<Utc>,
) -> Vec<RemoteRow> {
    repositories
        .iter()
        .enumerate()
        .filter(|(_, repository)| matches_remote(repository, query))
        .map(|(index, repository)| RemoteRow {
            index,
            full_name: repository.full_name.clone(),
            description: repository.description.clone().unwrap_or_default(),
            language: repository.language.clone().unwrap_or_default(),
            updated: repository
                .pushed_at
                .map(|pushed| {
                    format!(
                        "Updated {}",
                        relative_time(now.timestamp(), pushed.timestamp())
                    )
                })
                .unwrap_or_default(),
            is_private: repository.is_private,
            is_fork: repository.is_fork,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, TimeZone};

    use super::*;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 6, 15, 12, 0, 0).unwrap()
    }

    fn remote(
        full_name: &str,
        description: Option<&str>,
        language: Option<&str>,
    ) -> RemoteRepository {
        let (owner, name) = full_name.split_once('/').unwrap();
        RemoteRepository {
            full_name: full_name.to_string(),
            owner_login: owner.to_string(),
            name: name.to_string(),
            description: description.map(str::to_string),
            is_private: false,
            is_fork: false,
            default_branch: "main".to_string(),
            https_url: format!("https://github.com/{full_name}.git"),
            ssh_url: format!("git@github.com:{full_name}.git"),
            pushed_at: None,
            language: language.map(str::to_string),
            stargazers: 0,
        }
    }

    fn names(rows: &[RemoteRow]) -> Vec<&str> {
        rows.iter().map(|row| row.full_name.as_str()).collect()
    }

    #[test]
    fn empty_query_lists_everything_in_order() {
        let repositories = [remote("octo/a", None, None), remote("octo/b", None, None)];
        let rows = remote_rows(&repositories, "", now());
        assert_eq!(names(&rows), vec!["octo/a", "octo/b"]);
        assert_eq!(rows[1].index, 1);
    }

    #[test]
    fn query_matches_name_description_and_language() {
        let repositories = [
            remote("octo/gitrooter", Some("Git client"), Some("Rust")),
            remote("org/website", Some("Marketing site"), Some("TypeScript")),
            remote("octo/notes", None, None),
        ];
        let search = |query: &str| {
            remote_rows(&repositories, query, now())
                .into_iter()
                .map(|row| row.index)
                .collect::<Vec<_>>()
        };
        assert_eq!(search("ROOTER"), vec![0]);
        assert_eq!(search("marketing"), vec![1]);
        assert_eq!(search("rust"), vec![0]);
        assert_eq!(search("octo"), vec![0, 2]);
        assert_eq!(search("octo client"), vec![0]);
        assert!(search("nothing").is_empty());
    }

    #[test]
    fn rows_describe_badges_and_update_time() {
        let mut repository = remote("octo/fork", None, Some("Go"));
        repository.is_private = true;
        repository.is_fork = true;
        repository.pushed_at = Some(now() - Duration::days(3));
        let rows = remote_rows(&[repository], "", now());
        assert_eq!(
            rows[0],
            RemoteRow {
                index: 0,
                full_name: "octo/fork".to_string(),
                description: String::new(),
                language: "Go".to_string(),
                updated: "Updated 3 days ago".to_string(),
                is_private: true,
                is_fork: true,
            }
        );
    }
}
