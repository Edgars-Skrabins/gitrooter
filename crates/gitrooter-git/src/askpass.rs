use std::ffi::OsString;
use std::fmt;
use std::io::Write;
use std::process::{Command, ExitCode};

use zeroize::{ZeroizeOnDrop, Zeroizing};

use crate::{Error, GitCli, Result, SshPrompt};

pub const ASKPASS_ARGUMENT: &str = "--askpass";

const NO_BROWSER_SIGN_IN: &str = "credential.https://github.com.interactive=never";
pub(crate) const SSH_ASKPASS_REQUIRE: &str = "SSH_ASKPASS_REQUIRE";
const MARKER_VARIABLE: &str = "GITROOTER_ASKPASS";
const USERNAME_VARIABLE: &str = "GITROOTER_ASKPASS_USERNAME";
const TOKEN_VARIABLE: &str = "GITROOTER_ASKPASS_TOKEN";
const HOST_VARIABLE: &str = "GITROOTER_ASKPASS_HOST";
const ALLOW_HTTP_VARIABLE: &str = "GITROOTER_ASKPASS_ALLOW_HTTP";
const HTTPS_SCHEME: &str = "https";
const HTTP_SCHEME: &str = "http";

#[derive(Clone, PartialEq, Eq)]
pub struct HttpsCredential {
    username: String,
    token: Zeroizing<String>,
    host: String,
    allows_http: bool,
}

impl HttpsCredential {
    pub fn new(
        username: impl Into<String>,
        token: impl Into<String>,
        host: impl Into<String>,
    ) -> HttpsCredential {
        HttpsCredential {
            username: username.into(),
            token: Zeroizing::new(token.into()),
            host: host.into(),
            allows_http: false,
        }
    }

    pub fn for_plain_http_test_server(
        username: impl Into<String>,
        token: impl Into<String>,
        host: impl Into<String>,
    ) -> HttpsCredential {
        HttpsCredential {
            allows_http: true,
            ..HttpsCredential::new(username, token, host)
        }
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    pub fn token(&self) -> &str {
        self.token.as_str()
    }

    pub fn host(&self) -> &str {
        &self.host
    }
}

impl ZeroizeOnDrop for HttpsCredential {}

impl fmt::Debug for HttpsCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpsCredential")
            .field("username", &self.username)
            .field("token", &"<redacted>")
            .field("host", &self.host)
            .field("allows_http", &self.allows_http)
            .finish()
    }
}

struct Allowed<'a> {
    host: &'a str,
    allows_http: bool,
}

pub fn is_askpass_invocation() -> bool {
    std::env::var_os(MARKER_VARIABLE).is_some()
        || std::env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == ASKPASS_ARGUMENT)
}

pub fn run_askpass<I, S>(args: I, ask: impl FnOnce(SshPrompt) -> Option<String>) -> ExitCode
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let prompt = args
        .into_iter()
        .map(Into::into)
        .filter(|arg| arg != ASKPASS_ARGUMENT)
        .last()
        .unwrap_or_default();
    let username = std::env::var(USERNAME_VARIABLE).unwrap_or_default();
    let token = std::env::var(TOKEN_VARIABLE).unwrap_or_default();
    let host = std::env::var(HOST_VARIABLE).unwrap_or_default();
    let allowed = Allowed {
        host: &host,
        allows_http: std::env::var_os(ALLOW_HTTP_VARIABLE).is_some_and(|value| value == "1"),
    };
    let prompt = prompt.to_string_lossy();
    let reply = answer(&prompt, &username, &token, &allowed)
        .map(str::to_owned)
        .or_else(|| ask(SshPrompt::parse(&prompt)?))
        .map(Zeroizing::new);
    let Some(reply) = reply else {
        return ExitCode::FAILURE;
    };
    let mut stdout = std::io::stdout().lock();
    if writeln!(stdout, "{}", reply.as_str())
        .and_then(|()| stdout.flush())
        .is_ok()
    {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

pub(crate) fn configure_credential(
    command: &mut Command,
    cli: &GitCli,
    credential: Option<&HttpsCredential>,
) -> Result<()> {
    let Some(credential) = credential else {
        command.arg("-c").arg(NO_BROWSER_SIGN_IN);
        return Ok(());
    };
    let program = cli.askpass().ok_or(Error::AskpassNotConfigured)?;
    if let Some(helper) = helper_override(credential) {
        command.arg("-c").arg(helper);
    }
    command
        .env("GIT_ASKPASS", program)
        .env(MARKER_VARIABLE, "1")
        .env(USERNAME_VARIABLE, &credential.username)
        .env(TOKEN_VARIABLE, credential.token.as_str())
        .env(HOST_VARIABLE, &credential.host);
    if credential.allows_http {
        command.env(ALLOW_HTTP_VARIABLE, "1");
    } else {
        command.env_remove(ALLOW_HTTP_VARIABLE);
    }
    Ok(())
}

pub(crate) fn configure_ssh(command: &mut Command, cli: &GitCli) {
    if let Some(program) = cli.ssh_askpass() {
        command
            .env("SSH_ASKPASS", program)
            .env(SSH_ASKPASS_REQUIRE, "force")
            .env(MARKER_VARIABLE, "1");
    }
}

fn helper_override(credential: &HttpsCredential) -> Option<String> {
    if credential.host.is_empty() {
        return None;
    }
    let scheme = if credential.allows_http {
        HTTP_SCHEME
    } else {
        HTTPS_SCHEME
    };
    Some(format!("credential.{scheme}://{}.helper=", credential.host))
}

fn answer<'a>(
    prompt: &str,
    username: &'a str,
    token: &'a str,
    allowed: &Allowed<'_>,
) -> Option<&'a str> {
    let lowered = prompt.trim_start().to_ascii_lowercase();
    let reply = if lowered.starts_with("username for ") {
        username
    } else if lowered.starts_with("password for ") {
        token
    } else {
        return None;
    };
    if !is_allowed_url(prompt_url(prompt)?, allowed) {
        return None;
    }
    (!reply.is_empty()).then_some(reply)
}

fn prompt_url(prompt: &str) -> Option<&str> {
    let start = prompt.find('\'')?;
    let end = prompt.rfind('\'')?;
    (end > start).then(|| &prompt[start + 1..end])
}

fn is_allowed_url(url: &str, allowed: &Allowed<'_>) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let scheme_allowed = scheme.eq_ignore_ascii_case(HTTPS_SCHEME)
        || (allowed.allows_http && scheme.eq_ignore_ascii_case(HTTP_SCHEME));
    let authority = rest.split('/').next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    scheme_allowed && !allowed.host.is_empty() && host.eq_ignore_ascii_case(allowed.host)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GITHUB: Allowed<'static> = Allowed {
        host: "github.com",
        allows_http: false,
    };

    #[test]
    fn answers_username_prompts() {
        assert_eq!(
            answer(
                "Username for 'https://github.com': ",
                "octocat",
                "secret",
                &GITHUB
            ),
            Some("octocat")
        );
    }

    #[test]
    fn answers_password_prompts_with_the_token() {
        assert_eq!(
            answer(
                "Password for 'https://octocat@github.com': ",
                "octocat",
                "secret",
                &GITHUB
            ),
            Some("secret")
        );
        assert_eq!(
            answer(
                "Password for 'https://octocat@GitHub.com/owner/repo.git': ",
                "octocat",
                "secret",
                &GITHUB
            ),
            Some("secret")
        );
    }

    #[test]
    fn refuses_unknown_prompts_and_missing_values() {
        assert_eq!(
            answer(
                "Are you sure you want to continue connecting (yes/no)? ",
                "a",
                "b",
                &GITHUB
            ),
            None
        );
        assert_eq!(
            answer("Password for 'https://github.com': ", "a", "", &GITHUB),
            None
        );
        assert_eq!(
            answer("Username for 'https://github.com': ", "", "b", &GITHUB),
            None
        );
    }

    #[test]
    fn refuses_other_hosts_and_schemes() {
        for prompt in [
            "Password for 'https://octocat@evil.example': ",
            "Password for 'https://octocat@github.com.evil.example': ",
            "Password for 'https://octocat@github.com:8443': ",
            "Password for 'http://octocat@github.com': ",
            "Password for 'ftp://github.com': ",
            "Password for github.com: ",
            "Password for 'https://evil.example/github.com': ",
        ] {
            assert_eq!(answer(prompt, "a", "b", &GITHUB), None, "{prompt}");
        }
        let nothing = Allowed {
            host: "",
            allows_http: true,
        };
        assert_eq!(
            answer("Password for 'https://github.com': ", "a", "b", &nothing),
            None
        );
    }

    #[test]
    fn allows_plain_http_only_when_asked() {
        let local = Allowed {
            host: "127.0.0.1:8080",
            allows_http: true,
        };
        assert_eq!(
            answer("Password for 'http://a@127.0.0.1:8080': ", "a", "b", &local),
            Some("b")
        );
        assert_eq!(
            answer("Password for 'http://a@127.0.0.1:9090': ", "a", "b", &local),
            None
        );
    }

    #[test]
    fn overrides_credential_helpers_only_for_the_credential_host() {
        assert_eq!(
            helper_override(&HttpsCredential::new("a", "b", "github.com")).as_deref(),
            Some("credential.https://github.com.helper=")
        );
        assert_eq!(
            helper_override(&HttpsCredential::for_plain_http_test_server(
                "a",
                "b",
                "127.0.0.1:8080"
            ))
            .as_deref(),
            Some("credential.http://127.0.0.1:8080.helper=")
        );
        assert_eq!(helper_override(&HttpsCredential::new("a", "b", "")), None);
    }

    #[test]
    fn zeroizes_the_token_on_drop() {
        fn assert_zeroize_on_drop<T: ZeroizeOnDrop>(_: &T) {}
        let credential = HttpsCredential::new("octocat", "secret", "github.com");
        assert_zeroize_on_drop(&credential);
        assert_zeroize_on_drop(&credential.token);
        assert_eq!(credential.token(), "secret");
    }

    #[test]
    fn hides_the_token_from_debug_output() {
        let credential = HttpsCredential::new("octocat", "secret", "github.com");
        let text = format!("{credential:?}");
        assert!(text.contains("octocat"));
        assert!(!text.contains("secret"));
    }
}
