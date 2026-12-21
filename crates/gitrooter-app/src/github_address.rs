use gitrooter_github::RepositoryName;

const HTTPS: &str = "https://github.com/";
const SSH_PREFIXES: [&str; 2] = ["git@github.com:", "ssh://git@github.com/"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Https,
    Ssh,
}

pub fn protocol_of(url: &str) -> Option<Protocol> {
    parse(url).map(|(protocol, _)| protocol)
}

pub fn with_protocol(url: &str, protocol: Protocol) -> String {
    match parse(url) {
        Some((current, name)) if current != protocol => match protocol {
            Protocol::Https => format!("{HTTPS}{name}.git"),
            Protocol::Ssh => format!("{}{name}.git", SSH_PREFIXES[0]),
        },
        _ => url.to_owned(),
    }
}

pub fn repository_name(url: &str) -> Option<RepositoryName> {
    let (_, name) = parse(url)?;
    let (owner, name) = name.split_once('/')?;
    Some(RepositoryName::new(owner, name))
}

fn parse(url: &str) -> Option<(Protocol, &str)> {
    let url = url.trim();
    let (protocol, rest) = match strip_prefix(url, HTTPS) {
        Some(rest) => (Protocol::Https, rest),
        None => SSH_PREFIXES
            .iter()
            .find_map(|prefix| strip_prefix(url, prefix))
            .map(|rest| (Protocol::Ssh, rest))?,
    };
    let name = rest.trim_end_matches('/');
    let name = name.strip_suffix(".git").unwrap_or(name);
    let (owner, repository) = name.split_once('/')?;
    let valid = |part: &str| !part.is_empty() && !part.contains(['/', '?', '#']);
    (valid(owner) && valid(repository)).then_some((protocol, name))
}

fn strip_prefix<'a>(url: &'a str, prefix: &str) -> Option<&'a str> {
    url.get(..prefix.len())
        .filter(|start| start.eq_ignore_ascii_case(prefix))
        .map(|_| &url[prefix.len()..])
}

#[cfg(test)]
mod tests {
    use super::*;

    const HTTPS_URL: &str = "https://github.com/octocat/hello.git";
    const SSH_URL: &str = "git@github.com:octocat/hello.git";

    #[test]
    fn github_addresses_change_protocol() {
        for url in [
            HTTPS_URL,
            "HTTPS://GitHub.com/octocat/hello/",
            " https://github.com/octocat/hello ",
        ] {
            assert_eq!(protocol_of(url), Some(Protocol::Https), "{url}");
            assert_eq!(with_protocol(url, Protocol::Ssh), SSH_URL);
        }
        for url in [SSH_URL, "ssh://git@github.com/octocat/hello"] {
            assert_eq!(protocol_of(url), Some(Protocol::Ssh), "{url}");
            assert_eq!(
                repository_name(url),
                Some(RepositoryName::new("octocat", "hello"))
            );
            assert_eq!(with_protocol(url, Protocol::Https), HTTPS_URL);
        }
    }

    #[test]
    fn other_addresses_stay_as_they_are() {
        for url in [
            "https://gitlab.com/octocat/hello.git",
            "https://github.com.evil.example/octocat/hello.git",
            "https://github.com/octocat",
            "https://github.com/octocat/hello/pull/1",
            "git@example.com:octocat/hello.git",
        ] {
            assert_eq!(protocol_of(url), None, "{url}");
            assert_eq!(repository_name(url), None);
            assert_eq!(with_protocol(url, Protocol::Ssh), url);
        }
    }
}
