use std::ffi::OsString;
use std::io::Write;
use std::path::Path;
use std::process::{Command, ExitCode};

use zeroize::Zeroizing;

use crate::ssh_key::ssh_command;
use crate::{Error, GitCli, Result, SshPrompt};

pub const ASKPASS_ARGUMENT: &str = "--askpass";

const NO_BROWSER_SIGN_IN: &str = "credential.https://github.com.interactive=never";
pub(crate) const SSH_ASKPASS_REQUIRE: &str = "SSH_ASKPASS_REQUIRE";
const MARKER_VARIABLE: &str = "GITROOTER_ASKPASS";
const USERNAME_VARIABLE: &str = "GITROOTER_ASKPASS_USERNAME";
const HOST_VARIABLE: &str = "GITROOTER_ASKPASS_HOST";
const ACCOUNT_VARIABLE: &str = "GITROOTER_ASKPASS_ACCOUNT";
const ALLOW_HTTP_VARIABLE: &str = "GITROOTER_ASKPASS_ALLOW_HTTP";
const HTTPS_SCHEME: &str = "https";
const HTTP_SCHEME: &str = "http";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpsCredential {
    username: String,
    host: String,
    account: String,
    allows_http: bool,
}

impl HttpsCredential {
    pub fn new(username: impl Into<String>, host: impl Into<String>) -> HttpsCredential {
        HttpsCredential {
            username: username.into(),
            host: host.into(),
            account: String::new(),
            allows_http: false,
        }
    }

    pub fn for_account(self, account: impl Into<String>) -> HttpsCredential {
        HttpsCredential {
            account: account.into(),
            ..self
        }
    }

    pub fn for_plain_http_test_server(
        username: impl Into<String>,
        host: impl Into<String>,
    ) -> HttpsCredential {
        HttpsCredential {
            allows_http: true,
            ..HttpsCredential::new(username, host)
        }
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    pub fn host(&self) -> &str {
        &self.host
    }
}

struct Allowed<'a> {
    host: &'a str,
    allows_http: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Question {
    Username,
    Password,
}

pub fn is_askpass_invocation() -> bool {
    std::env::var_os(MARKER_VARIABLE).is_some()
        || std::env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == ASKPASS_ARGUMENT)
}

pub fn run_askpass<I, S>(
    args: I,
    token: impl FnOnce(&str) -> Option<String>,
    ask: impl FnOnce(SshPrompt) -> Option<String>,
) -> ExitCode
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
    let host = std::env::var(HOST_VARIABLE).unwrap_or_default();
    let account = std::env::var(ACCOUNT_VARIABLE).unwrap_or_default();
    let allowed = Allowed {
        host: &host,
        allows_http: std::env::var_os(ALLOW_HTTP_VARIABLE).is_some_and(|value| value == "1"),
    };
    let prompt = prompt.to_string_lossy();
    let reply = question(&prompt, &allowed)
        .and_then(|question| match question {
            Question::Username => Some(username),
            Question::Password => token(&account),
        })
        .filter(|reply| !reply.is_empty())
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
        .env(HOST_VARIABLE, &credential.host)
        .env(ACCOUNT_VARIABLE, &credential.account);
    if credential.allows_http {
        command.env(ALLOW_HTTP_VARIABLE, "1");
    } else {
        command.env_remove(ALLOW_HTTP_VARIABLE);
    }
    Ok(())
}

pub(crate) fn configure_ssh(command: &mut Command, cli: &GitCli, dir: &Path) -> Result<()> {
    if let Some(key) = cli.ssh_key()
        && !cli.has_env("GIT_SSH_COMMAND")
        && !cli.has_env("GIT_SSH")
        && cli.config_value(dir, "core.sshCommand")?.is_none()
    {
        command.env("GIT_SSH_COMMAND", ssh_command(key));
    }
    if let Some(program) = cli.ssh_askpass() {
        command
            .env("SSH_ASKPASS", program)
            .env(SSH_ASKPASS_REQUIRE, "force")
            .env(MARKER_VARIABLE, "1");
    }
    Ok(())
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

fn question(prompt: &str, allowed: &Allowed<'_>) -> Option<Question> {
    let lowered = prompt.trim_start().to_ascii_lowercase();
    let question = if lowered.starts_with("username for ") {
        Question::Username
    } else if lowered.starts_with("password for ") {
        Question::Password
    } else {
        return None;
    };
    is_allowed_url(prompt_url(prompt)?, allowed).then_some(question)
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
    fn recognises_username_and_password_prompts() {
        for (prompt, expected) in [
            ("Username for 'https://github.com': ", Question::Username),
            (
                "Password for 'https://octocat@github.com': ",
                Question::Password,
            ),
            (
                "Password for 'https://octocat@GitHub.com/owner/repo.git': ",
                Question::Password,
            ),
        ] {
            assert_eq!(question(prompt, &GITHUB), Some(expected), "{prompt}");
        }
        assert_eq!(
            question(
                "Are you sure you want to continue connecting (yes/no)? ",
                &GITHUB
            ),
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
            assert_eq!(question(prompt, &GITHUB), None, "{prompt}");
        }
        let nothing = Allowed {
            host: "",
            allows_http: true,
        };
        assert_eq!(
            question("Password for 'https://github.com': ", &nothing),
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
            question("Password for 'http://a@127.0.0.1:8080': ", &local),
            Some(Question::Password)
        );
        assert_eq!(
            question("Password for 'http://a@127.0.0.1:9090': ", &local),
            None
        );
    }

    #[test]
    fn overrides_credential_helpers_only_for_the_credential_host() {
        assert_eq!(
            helper_override(&HttpsCredential::new("a", "github.com")).as_deref(),
            Some("credential.https://github.com.helper=")
        );
        assert_eq!(
            helper_override(&HttpsCredential::for_plain_http_test_server(
                "a",
                "127.0.0.1:8080"
            ))
            .as_deref(),
            Some("credential.http://127.0.0.1:8080.helper=")
        );
        assert_eq!(helper_override(&HttpsCredential::new("a", "")), None);
    }
}
