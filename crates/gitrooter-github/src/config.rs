pub const CLIENT_ID_PLACEHOLDER: &str = "GITROOTER_CLIENT_ID_UNSET";

const CLIENT_ID: &str = match option_env!("GITROOTER_GITHUB_CLIENT_ID") {
    Some(client_id) => client_id,
    None => CLIENT_ID_PLACEHOLDER,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubConfig {
    pub api_base: String,
    pub oauth_base: String,
    pub client_id: String,
}

impl GitHubConfig {
    pub fn is_client_id_configured(&self) -> bool {
        !self.client_id.is_empty() && self.client_id != CLIENT_ID_PLACEHOLDER
    }

    pub(crate) fn api_url(&self, path: &str) -> String {
        format!("{}{path}", self.api_base.trim_end_matches('/'))
    }

    pub(crate) fn oauth_url(&self, path: &str) -> String {
        format!("{}{path}", self.oauth_base.trim_end_matches('/'))
    }
}

impl Default for GitHubConfig {
    fn default() -> Self {
        Self {
            api_base: "https://api.github.com".to_string(),
            oauth_base: "https://github.com".to_string(),
            client_id: CLIENT_ID.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(client_id: &str) -> GitHubConfig {
        GitHubConfig {
            client_id: client_id.to_string(),
            ..GitHubConfig::default()
        }
    }

    #[test]
    fn placeholder_client_id_is_not_configured() {
        assert!(!config(CLIENT_ID_PLACEHOLDER).is_client_id_configured());
        assert!(!config("").is_client_id_configured());
        assert!(config("Iv1.abc").is_client_id_configured());
    }

    #[test]
    fn urls_join_base_and_path() {
        let config = GitHubConfig {
            api_base: "http://localhost:1234/".to_string(),
            oauth_base: "http://localhost:5678".to_string(),
            client_id: "id".to_string(),
        };
        assert_eq!(config.api_url("/user"), "http://localhost:1234/user");
        assert_eq!(
            config.oauth_url("/login/device/code"),
            "http://localhost:5678/login/device/code"
        );
    }
}
