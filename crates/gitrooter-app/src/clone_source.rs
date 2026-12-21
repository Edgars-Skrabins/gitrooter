use std::path::Path;

use gitrooter_github::RemoteRepository;

const SCHEMES: [&str; 6] = ["https", "http", "ssh", "git", "git+ssh", "file"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloneSource {
    Remote(RemoteRepository),
    Url(String),
}

impl CloneSource {
    pub fn url(&self) -> &str {
        match self {
            Self::Remote(repository) => &repository.https_url,
            Self::Url(url) => url.trim(),
        }
    }

    pub fn is_valid(&self) -> bool {
        self.folder_name().is_some()
            && match self {
                Self::Remote(_) => true,
                Self::Url(url) => is_repository_url(url.trim()),
            }
    }

    pub fn folder_name(&self) -> Option<String> {
        match self {
            Self::Remote(repository) => valid_name(&repository.name),
            Self::Url(url) => name_from_url(url),
        }
    }
}

fn name_from_url(url: &str) -> Option<String> {
    let trimmed = url.trim().trim_end_matches(['/', '\\']);
    let last = trimmed.rsplit(['/', '\\', ':']).next()?;
    valid_name(last.strip_suffix(".git").unwrap_or(last))
}

fn is_repository_url(url: &str) -> bool {
    if let Some((scheme, rest)) = url.split_once("://") {
        return SCHEMES.contains(&scheme.to_lowercase().as_str()) && !rest.is_empty();
    }
    if Path::new(url).is_absolute() {
        return true;
    }
    url.split_once(':').is_some_and(|(host, path)| {
        host.len() > 1
            && !path.is_empty()
            && !host.contains(|c: char| c.is_whitespace() || c == '/' || c == '\\')
    })
}

fn valid_name(name: &str) -> Option<String> {
    let name = name.trim();
    let invalid = name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']);
    (!invalid).then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url_name(url: &str) -> Option<String> {
        CloneSource::Url(url.to_string()).folder_name()
    }

    #[test]
    fn names_come_from_the_last_url_segment() {
        assert_eq!(
            url_name("https://github.com/octocat/hello-world.git").as_deref(),
            Some("hello-world")
        );
        assert_eq!(
            url_name("https://github.com/octocat/hello-world/").as_deref(),
            Some("hello-world")
        );
        assert_eq!(
            url_name("git@github.com:octocat/spoon-knife.git").as_deref(),
            Some("spoon-knife")
        );
        assert_eq!(url_name("git@host:repo.git").as_deref(), Some("repo"));
        assert_eq!(
            url_name("file:///C:/temp/origin.git").as_deref(),
            Some("origin")
        );
        assert_eq!(url_name(r"C:\temp\local").as_deref(), Some("local"));
    }

    #[test]
    fn urls_without_a_name_are_rejected() {
        assert_eq!(url_name(""), None);
        assert_eq!(url_name("   "), None);
        assert_eq!(url_name("https://github.com/.git"), None);
        assert_eq!(url_name("https://github.com/.."), None);
    }

    #[test]
    fn only_repository_addresses_can_be_cloned() {
        let valid = |url: &str| CloneSource::Url(url.to_string()).is_valid();
        let local = std::env::temp_dir().join("origin");
        for url in [
            "https://github.com/octocat/hello-world",
            "HTTPS://example.com/a/b.git",
            "ssh://git@example.com:2222/a/b.git",
            "git@github.com:octocat/spoon-knife.git",
            "work:team/repo",
            " file:///C:/temp/origin.git ",
            &local.display().to_string(),
        ] {
            assert!(valid(url), "{url}");
        }
        for url in [
            "",
            "not a url",
            "hello-world",
            "octocat/hello-world",
            "note to self: clone it",
            "https://",
            "javascript://alert",
        ] {
            assert!(!valid(url), "{url}");
        }
    }

    #[test]
    fn url_sources_are_trimmed() {
        let source = CloneSource::Url("  https://github.com/o/r.git \n".to_string());
        assert_eq!(source.url(), "https://github.com/o/r.git");
    }
}
