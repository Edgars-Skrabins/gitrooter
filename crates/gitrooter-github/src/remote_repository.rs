use chrono::{DateTime, Utc};
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "RepositoryResponse")]
pub struct RemoteRepository {
    pub full_name: String,
    pub owner_login: String,
    pub name: String,
    pub description: Option<String>,
    pub is_private: bool,
    pub is_fork: bool,
    pub default_branch: String,
    pub https_url: String,
    pub ssh_url: String,
    pub pushed_at: Option<DateTime<Utc>>,
    pub language: Option<String>,
    pub stargazers: u32,
}

#[derive(Deserialize)]
struct OwnerResponse {
    login: String,
}

#[derive(Deserialize)]
struct RepositoryResponse {
    full_name: String,
    owner: OwnerResponse,
    name: String,
    description: Option<String>,
    private: bool,
    fork: bool,
    #[serde(default)]
    default_branch: String,
    clone_url: String,
    ssh_url: String,
    pushed_at: Option<DateTime<Utc>>,
    language: Option<String>,
    #[serde(default)]
    stargazers_count: u32,
}

impl From<RepositoryResponse> for RemoteRepository {
    fn from(response: RepositoryResponse) -> Self {
        Self {
            full_name: response.full_name,
            owner_login: response.owner.login,
            name: response.name,
            description: response.description,
            is_private: response.private,
            is_fork: response.fork,
            default_branch: response.default_branch,
            https_url: response.clone_url,
            ssh_url: response.ssh_url,
            pushed_at: response.pushed_at,
            language: response.language,
            stargazers: response.stargazers_count,
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use serde_json::json;

    use super::*;

    #[test]
    fn maps_github_fields() {
        let repository: RemoteRepository = serde_json::from_value(json!({
            "id": 1296269,
            "full_name": "octo-org/hello-world",
            "owner": { "login": "octo-org", "id": 1 },
            "name": "hello-world",
            "description": "My first repository",
            "private": true,
            "fork": false,
            "default_branch": "main",
            "clone_url": "https://github.com/octo-org/hello-world.git",
            "ssh_url": "git@github.com:octo-org/hello-world.git",
            "pushed_at": "2026-01-02T03:04:05Z",
            "language": "Rust",
            "stargazers_count": 42
        }))
        .unwrap();
        assert_eq!(
            repository,
            RemoteRepository {
                full_name: "octo-org/hello-world".to_string(),
                owner_login: "octo-org".to_string(),
                name: "hello-world".to_string(),
                description: Some("My first repository".to_string()),
                is_private: true,
                is_fork: false,
                default_branch: "main".to_string(),
                https_url: "https://github.com/octo-org/hello-world.git".to_string(),
                ssh_url: "git@github.com:octo-org/hello-world.git".to_string(),
                pushed_at: Some(Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap()),
                language: Some("Rust".to_string()),
                stargazers: 42,
            }
        );
    }

    #[test]
    fn accepts_missing_optional_fields() {
        let repository: RemoteRepository = serde_json::from_value(json!({
            "full_name": "octocat/empty",
            "owner": { "login": "octocat" },
            "name": "empty",
            "description": null,
            "private": false,
            "fork": true,
            "clone_url": "https://github.com/octocat/empty.git",
            "ssh_url": "git@github.com:octocat/empty.git",
            "pushed_at": null,
            "language": null
        }))
        .unwrap();
        assert_eq!(repository.description, None);
        assert!(repository.is_fork);
        assert_eq!(repository.default_branch, "");
        assert_eq!(repository.pushed_at, None);
        assert_eq!(repository.stargazers, 0);
    }
}
