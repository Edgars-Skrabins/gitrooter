use std::ffi::OsString;
use std::fmt;
use std::io::Write;
use std::process::{Command, ExitCode};

use crate::{Error, GitCli, Result};

pub const ASKPASS_ARGUMENT: &str = "--askpass";

const MARKER_VARIABLE: &str = "GITROOTER_ASKPASS";
const USERNAME_VARIABLE: &str = "GITROOTER_ASKPASS_USERNAME";
const TOKEN_VARIABLE: &str = "GITROOTER_ASKPASS_TOKEN";

#[derive(Clone, PartialEq, Eq)]
pub struct HttpsCredential {
    pub username: String,
    pub token: String,
}

impl fmt::Debug for HttpsCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpsCredential")
            .field("username", &self.username)
            .field("token", &"<redacted>")
            .finish()
    }
}

pub fn is_askpass_invocation() -> bool {
    std::env::var_os(MARKER_VARIABLE).is_some()
        || std::env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == ASKPASS_ARGUMENT)
}

pub fn run_askpass<I, S>(args: I) -> ExitCode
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
    let Some(reply) = answer(&prompt.to_string_lossy(), &username, &token) else {
        return ExitCode::FAILURE;
    };
    let mut stdout = std::io::stdout().lock();
    if writeln!(stdout, "{reply}")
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
        return Ok(());
    };
    let program = cli.askpass().ok_or(Error::AskpassNotConfigured)?;
    command
        .args(["-c", "credential.helper="])
        .env("GIT_ASKPASS", program)
        .env(MARKER_VARIABLE, "1")
        .env(USERNAME_VARIABLE, &credential.username)
        .env(TOKEN_VARIABLE, &credential.token);
    Ok(())
}

fn answer<'a>(prompt: &str, username: &'a str, token: &'a str) -> Option<&'a str> {
    let prompt = prompt.trim_start().to_ascii_lowercase();
    let reply = if prompt.starts_with("username") {
        username
    } else if prompt.starts_with("password") {
        token
    } else {
        return None;
    };
    (!reply.is_empty()).then_some(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_username_prompts() {
        assert_eq!(
            answer("Username for 'https://github.com': ", "octocat", "secret"),
            Some("octocat")
        );
    }

    #[test]
    fn answers_password_prompts_with_the_token() {
        assert_eq!(
            answer(
                "Password for 'https://octocat@github.com': ",
                "octocat",
                "secret"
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
                "b"
            ),
            None
        );
        assert_eq!(answer("Password for 'https://github.com': ", "a", ""), None);
        assert_eq!(answer("Username for 'https://github.com': ", "", "b"), None);
    }

    #[test]
    fn hides_the_token_from_debug_output() {
        let credential = HttpsCredential {
            username: "octocat".to_owned(),
            token: "secret".to_owned(),
        };
        let text = format!("{credential:?}");
        assert!(text.contains("octocat"));
        assert!(!text.contains("secret"));
    }
}
