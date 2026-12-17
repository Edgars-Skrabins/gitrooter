pub const SUMMARY_LIMIT: usize = 72;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommitInput<'a> {
    pub summary: &'a str,
    pub amend: bool,
    pub staged: usize,
    pub conflicts: usize,
    pub busy: bool,
}

pub fn summary_length(summary: &str) -> usize {
    summary.trim().chars().count()
}

pub fn summary_too_long(summary: &str) -> bool {
    summary_length(summary) > SUMMARY_LIMIT
}

pub fn commit_message(summary: &str, description: &str) -> Option<String> {
    let summary = summary.trim();
    if summary.is_empty() {
        return None;
    }
    let description = description.trim_end();
    let description = description.trim_start_matches(['\n', '\r']);
    if description.trim().is_empty() {
        Some(summary.to_owned())
    } else {
        Some(format!("{summary}\n\n{description}"))
    }
}

pub fn split_message(message: &str) -> (String, String) {
    let message = message.trim_start_matches(['\n', '\r']).trim_end();
    let (summary, rest) = message.split_once('\n').unwrap_or((message, ""));
    (
        summary.trim().to_owned(),
        rest.trim_start_matches(['\n', '\r']).to_owned(),
    )
}

pub fn blocked_reason(input: &CommitInput<'_>) -> Option<&'static str> {
    if input.busy {
        Some("Committing…")
    } else if input.conflicts > 0 {
        Some("Resolve conflicts before committing")
    } else if input.staged == 0 && !input.amend {
        Some("Stage changes to commit")
    } else if input.summary.trim().is_empty() {
        Some("Enter a summary")
    } else {
        None
    }
}

pub fn counter_text(summary: &str) -> String {
    let length = summary_length(summary);
    if length > SUMMARY_LIMIT {
        format!("{length}/{SUMMARY_LIMIT} · keep summaries short")
    } else {
        format!("{length}/{SUMMARY_LIMIT}")
    }
}

pub fn commit_label(staged: usize, amend: bool) -> String {
    match (amend, staged) {
        (true, _) => "Amend last commit".to_owned(),
        (false, 1) => "Commit 1 file".to_owned(),
        (false, 0) => "Commit".to_owned(),
        (false, count) => format!("Commit {count} files"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input<'a>(summary: &'a str) -> CommitInput<'a> {
        CommitInput {
            summary,
            amend: false,
            staged: 2,
            conflicts: 0,
            busy: false,
        }
    }

    #[test]
    fn an_empty_summary_cannot_commit() {
        assert_eq!(commit_message("", "body"), None);
        assert_eq!(commit_message("   \t", "body"), None);
        assert_eq!(blocked_reason(&input("  ")), Some("Enter a summary"));
        assert_eq!(blocked_reason(&input("Fix it")), None);
    }

    #[test]
    fn builds_the_message_from_summary_and_description() {
        assert_eq!(commit_message(" Fix it ", "").as_deref(), Some("Fix it"));
        assert_eq!(
            commit_message("Fix it", " \n \n").as_deref(),
            Some("Fix it")
        );
        assert_eq!(
            commit_message("Fix it", "\n  indented first\nsecond\n\n").as_deref(),
            Some("Fix it\n\n  indented first\nsecond")
        );
    }

    #[test]
    fn splits_a_message_for_amending() {
        assert_eq!(
            split_message("Summary\n\nLine one\nLine two\n"),
            ("Summary".to_owned(), "Line one\nLine two".to_owned())
        );
        assert_eq!(split_message("Only\n"), ("Only".to_owned(), String::new()));
        assert_eq!(
            split_message("Summary\nno blank line"),
            ("Summary".to_owned(), "no blank line".to_owned())
        );
    }

    #[test]
    fn counts_characters_and_warns_past_the_limit() {
        let exact = "é".repeat(SUMMARY_LIMIT);
        assert_eq!(summary_length(&exact), SUMMARY_LIMIT);
        assert!(!summary_too_long(&exact));
        assert_eq!(counter_text(&exact), "72/72");
        let long = format!("{exact}x");
        assert!(summary_too_long(&long));
        assert_eq!(counter_text(&long), "73/72 · keep summaries short");
    }

    #[test]
    fn explains_why_a_commit_is_blocked() {
        let mut nothing_staged = input("Fix");
        nothing_staged.staged = 0;
        assert_eq!(
            blocked_reason(&nothing_staged),
            Some("Stage changes to commit")
        );
        nothing_staged.amend = true;
        assert_eq!(blocked_reason(&nothing_staged), None);
        let mut conflicted = input("Fix");
        conflicted.conflicts = 1;
        assert_eq!(
            blocked_reason(&conflicted),
            Some("Resolve conflicts before committing")
        );
        let mut busy = input("Fix");
        busy.busy = true;
        assert_eq!(blocked_reason(&busy), Some("Committing…"));
    }

    #[test]
    fn labels_the_commit_button() {
        assert_eq!(commit_label(0, false), "Commit");
        assert_eq!(commit_label(1, false), "Commit 1 file");
        assert_eq!(commit_label(3, false), "Commit 3 files");
        assert_eq!(commit_label(3, true), "Amend last commit");
    }
}
