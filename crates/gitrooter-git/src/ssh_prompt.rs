const NEW_SERVER: &str = "are you sure you want to continue connecting";
const NEW_SERVER_AGAIN: &str = "please type 'yes', 'no'";
const FINGERPRINT: &str = "SHA256:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SshPrompt {
    TrustServer {
        host: String,
        fingerprint: Option<String>,
    },
    Passphrase {
        key: String,
    },
    Secret {
        question: String,
    },
}

impl SshPrompt {
    pub fn parse(prompt: &str) -> Option<SshPrompt> {
        let prompt = prompt.trim();
        let lowered = prompt.to_ascii_lowercase();
        if lowered.contains("://") {
            return None;
        }
        if lowered.contains(NEW_SERVER) || lowered.contains(NEW_SERVER_AGAIN) {
            return Some(SshPrompt::TrustServer {
                host: quoted(prompt).unwrap_or_default().to_owned(),
                fingerprint: fingerprint(prompt),
            });
        }
        if lowered.starts_with("enter passphrase for ") {
            let key = prompt["enter passphrase for ".len()..].trim_end_matches(':');
            let key = key.strip_prefix("key ").unwrap_or(key);
            return Some(SshPrompt::Passphrase {
                key: key.trim_matches(['\'', '"']).to_owned(),
            });
        }
        let asks_for_secret = lowered.contains("'s password:")
            || lowered.starts_with("enter pin for ")
            || (lowered.starts_with('(') && lowered.contains('@') && lowered.contains(") "));
        asks_for_secret.then(|| SshPrompt::Secret {
            question: prompt.trim_end_matches(':').to_owned(),
        })
    }
}

fn quoted(prompt: &str) -> Option<&str> {
    let start = prompt.find('\'')? + 1;
    let length = prompt[start..].find('\'')?;
    Some(&prompt[start..start + length]).filter(|text| *text != "yes")
}

fn fingerprint(prompt: &str) -> Option<String> {
    let start = prompt.find(FINGERPRINT)?;
    let text: String = prompt[start..]
        .chars()
        .take_while(|character| !character.is_whitespace())
        .collect();
    Some(text.trim_end_matches('.').to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_servers_show_their_name_and_fingerprint() {
        let prompt = "The authenticity of host 'github.com (140.82.121.4)' can't be established.\nED25519 key fingerprint is SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU.\nThis key is not known by any other names.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";
        assert_eq!(
            SshPrompt::parse(prompt),
            Some(SshPrompt::TrustServer {
                host: "github.com (140.82.121.4)".to_owned(),
                fingerprint: Some("SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU".to_owned()),
            })
        );
        assert_eq!(
            SshPrompt::parse("Please type 'yes', 'no' or the fingerprint: "),
            Some(SshPrompt::TrustServer {
                host: String::new(),
                fingerprint: None,
            })
        );
    }

    #[test]
    fn secrets_are_recognised() {
        assert_eq!(
            SshPrompt::parse("Enter passphrase for key '/home/me/.ssh/id_ed25519': "),
            Some(SshPrompt::Passphrase {
                key: "/home/me/.ssh/id_ed25519".to_owned()
            })
        );
        assert_eq!(
            SshPrompt::parse("Enter passphrase for \"C:\\key\": "),
            Some(SshPrompt::Passphrase {
                key: "C:\\key".to_owned()
            })
        );
        for prompt in [
            "git@example.com's password: ",
            "(git@example.com) Verification code: ",
            "Enter PIN for ED25519-SK key /home/me/.ssh/id: ",
        ] {
            assert!(matches!(
                SshPrompt::parse(prompt),
                Some(SshPrompt::Secret { .. })
            ));
        }
    }

    #[test]
    fn other_questions_are_refused() {
        for prompt in [
            "",
            "Username for 'https://example.com': ",
            "Password for 'https://me@example.com': ",
            "Type your GitHub token: ",
        ] {
            assert_eq!(SshPrompt::parse(prompt), None, "{prompt}");
        }
    }
}
