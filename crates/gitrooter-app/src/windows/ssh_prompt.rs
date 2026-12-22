use std::cell::RefCell;
use std::rc::Rc;

use gitrooter_git::SshPrompt;
use gitrooter_store::{Settings, StorePaths};
use slint::{CloseRequestResponse, ComponentHandle};

use crate::theme::{ThemeChoice, apply_frame_theme_when_shown, apply_theme};
use crate::{SshPromptWindow, Tone};

const TRUST: &str = "yes";
const GITHUB: &str = "github.com";
const GITHUB_FINGERPRINTS: [&str; 3] = [
    "SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU",
    "SHA256:p2QAMXNIC1TJYWeIOttrVc98/R1BUFWu3/LiyKgUfQM",
    "SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s",
];

#[derive(Debug, Clone, PartialEq)]
struct Question {
    title: String,
    message: String,
    detail: String,
    hint: String,
    tone: Tone,
    secret: bool,
}

pub fn ask(prompt: SshPrompt) -> Option<String> {
    match show(&question(&prompt)) {
        Ok(answer) => answer,
        Err(error) => {
            eprintln!("GitRooter could not show the question: {error}");
            None
        }
    }
}

fn show(question: &Question) -> Result<Option<String>, slint::PlatformError> {
    let window = SshPromptWindow::new()?;
    let theme = saved_theme();
    apply_theme(&window, theme);
    window.set_heading(question.title.as_str().into());
    window.set_message(question.message.as_str().into());
    window.set_detail(question.detail.as_str().into());
    window.set_hint(question.hint.as_str().into());
    window.set_hint_tone(question.tone);
    window.set_secret(question.secret);
    let answer = Rc::new(RefCell::new(None));
    let given = Rc::clone(&answer);
    window.on_answered(move |text| {
        *given.borrow_mut() = Some(text.to_string());
        quit();
    });
    window.on_cancelled(quit);
    window.window().on_close_requested(|| {
        quit();
        CloseRequestResponse::HideWindow
    });
    window.show()?;
    apply_frame_theme_when_shown(&window, theme.mode);
    slint::run_event_loop_until_quit()?;
    let secret = question.secret;
    let answer = answer.borrow_mut().take();
    Ok(answer.map(|text| if secret { text } else { TRUST.to_owned() }))
}

fn quit() {
    if let Err(error) = slint::quit_event_loop() {
        eprintln!("GitRooter could not close the question: {error}");
    }
}

fn saved_theme() -> ThemeChoice {
    let settings = StorePaths::locate()
        .and_then(|paths| Settings::load(&paths))
        .map(|settings| settings.value)
        .unwrap_or_default();
    ThemeChoice::from(&settings)
}

fn question(prompt: &SshPrompt) -> Question {
    match prompt {
        SshPrompt::TrustServer { host, fingerprint } => trust_question(host, fingerprint.as_deref()),
        SshPrompt::Passphrase { key } => Question {
            title: "Unlock your SSH key".to_owned(),
            message: "Enter the passphrase of this key. GitRooter does not save it. Load the key into ssh-agent to be asked less often.".to_owned(),
            detail: key.clone(),
            hint: String::new(),
            tone: Tone::Neutral,
            secret: true,
        },
        SshPrompt::Secret { question } => Question {
            title: "The server asks for something".to_owned(),
            message: "Your answer is sent to the server and not saved.".to_owned(),
            detail: question.clone(),
            hint: String::new(),
            tone: Tone::Neutral,
            secret: true,
        },
    }
}

fn trust_question(host: &str, fingerprint: Option<&str>) -> Question {
    let name = host.split(' ').next().unwrap_or_default();
    let (hint, tone) = match fingerprint {
        Some(fingerprint) if name == GITHUB => {
            if GITHUB_FINGERPRINTS.contains(&fingerprint) {
                ("This is the fingerprint GitHub publishes.", Tone::Success)
            } else {
                (
                    "This is not a fingerprint GitHub publishes. Someone may be pretending to be GitHub, so do not connect.",
                    Tone::Danger,
                )
            }
        }
        _ => (
            "Compare the fingerprint with the one the server's owner publishes.",
            Tone::Warning,
        ),
    };
    Question {
        title: "Connect to a new server?".to_owned(),
        message: if host.is_empty() {
            "SSH does not know this server yet.".to_owned()
        } else {
            format!("SSH does not know {host} yet.")
        },
        detail: fingerprint.unwrap_or_default().to_owned(),
        hint: hint.to_owned(),
        tone,
        secret: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_is_recognised_by_its_fingerprint() {
        let tone = |host, fingerprint| trust_question(host, Some(fingerprint)).tone;
        let known = GITHUB_FINGERPRINTS[0];
        assert_eq!(tone("github.com (140.82.121.4)", known), Tone::Success);
        assert_eq!(tone("github.com (1.2.3.4)", "SHA256:other"), Tone::Danger);
        assert_eq!(
            tone("github.com.evil.example (1.2.3.4)", known),
            Tone::Warning
        );
        assert_eq!(trust_question("", None).tone, Tone::Warning);
    }
}
