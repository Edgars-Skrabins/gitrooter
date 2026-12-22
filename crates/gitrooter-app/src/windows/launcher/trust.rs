use std::path::Path;
use std::rc::Weak;

use super::LauncherController;
use crate::app_context::{AppContext, UntrustedPrograms};

const MOST_SHOWN: usize = 5;
const MOST_CHARACTERS: usize = 120;

impl LauncherController {
    pub(super) fn wire_trust(&self, context: Weak<AppContext>) {
        let handle = self.handle.clone();
        self.window.on_trust_confirmed(move || {
            let untrusted = handle.state().untrusted.take();
            if let (Some(context), Some(untrusted)) = (context.upgrade(), untrusted) {
                context.trust_and_open(untrusted);
            }
        });
    }

    pub fn ask_for_trust(&self, untrusted: UntrustedPrograms) {
        self.window
            .set_trust_title(format!("Open {}?", folder_name(&untrusted.path)).into());
        self.window
            .set_trust_message(trust_message(&untrusted.programs).into());
        self.handle.state().untrusted = Some(untrusted);
        self.window.set_trust_open(true);
    }
}

fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

fn trust_message(programs: &[String]) -> String {
    let mut lines: Vec<String> = programs
        .iter()
        .take(MOST_SHOWN)
        .map(|program| shortened(program))
        .collect();
    let left = programs.len().saturating_sub(MOST_SHOWN);
    if left > 0 {
        lines.push(format!("and {left} more"));
    }
    format!(
        "The Git settings inside this repository run programs on your computer or change how it connects to servers, some of them as soon as it is opened. A changed connection can expose your GitHub token:\n\n{}\n\nOnly open it if you know where it comes from.",
        lines.join("\n")
    )
}

fn shortened(program: &str) -> String {
    let line = program.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= MOST_CHARACTERS {
        return line;
    }
    let start: String = line.chars().take(MOST_CHARACTERS).collect();
    format!("{start}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lists_and_values_are_shortened() {
        let programs: Vec<String> = (0..7).map(|number| format!("a{number} = b\n c")).collect();
        let message = trust_message(&programs);
        assert!(message.contains("a0 = b c\n"));
        assert!(message.contains("a4 = b c\nand 2 more\n"));
        assert!(!message.contains("a5"));
        assert_eq!(
            shortened(&"x".repeat(200)).chars().count(),
            MOST_CHARACTERS + 1
        );
    }
}
