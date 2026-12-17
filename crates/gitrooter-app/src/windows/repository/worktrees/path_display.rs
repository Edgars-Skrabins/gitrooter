use std::path::Path;

const ELLIPSIS: char = '…';

pub fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

pub fn middle_truncate(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_owned();
    }
    if max_chars == 0 {
        return String::new();
    }
    let keep = max_chars - 1;
    let mut head = keep * 2 / 5;
    let tail = keep - head;
    let mut tail_start = chars.len() - tail;
    if tail_start < chars.len() && !is_separator(chars[tail_start]) {
        let reach = tail / 2;
        let before = tail_start.saturating_sub(reach.min(head))..tail_start;
        let after = tail_start..(tail_start + reach).min(chars.len());
        if let Some(found) = chars[before.clone()]
            .iter()
            .rposition(|character| is_separator(*character))
        {
            let back = tail_start - (before.start + found);
            tail_start -= back;
            head -= back;
        } else if let Some(found) = chars[after]
            .iter()
            .position(|character| is_separator(*character))
        {
            tail_start += found;
            head += found;
        }
    }
    chars[..head]
        .iter()
        .chain(std::iter::once(&ELLIPSIS))
        .chain(&chars[tail_start..])
        .collect()
}

fn is_separator(character: char) -> bool {
    character == '/' || character == '\\'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_unchanged() {
        assert_eq!(middle_truncate("D:\\repo", 20), "D:\\repo");
        assert_eq!(middle_truncate("abc", 3), "abc");
    }

    #[test]
    fn long_paths_keep_both_ends() {
        let path = "D:\\SoftwareDevelopment\\GitRooter\\.claude\\worktrees\\agent-git-read";
        let short = middle_truncate(path, 40);
        assert_eq!(short.chars().count(), 40);
        assert!(short.starts_with("D:\\Software"));
        assert!(short.ends_with("\\worktrees\\agent-git-read"));
        assert!(short.contains('…'));
    }

    #[test]
    fn the_tail_starts_at_a_separator_when_one_is_close() {
        assert_eq!(
            middle_truncate("/home/user/projects/app/worktrees/agent-01", 24),
            "/hom…/worktrees/agent-01"
        );
    }

    #[test]
    fn plain_text_is_cut_in_the_middle() {
        assert_eq!(
            middle_truncate("abcdefghijklmnopqrstuvwxyz", 11),
            "abcd…uvwxyz"
        );
        assert_eq!(middle_truncate("abcdef", 1), "…");
        assert_eq!(middle_truncate("abcdef", 0), "");
    }

    #[test]
    fn counts_characters_not_bytes() {
        assert_eq!(middle_truncate("ääääääääää", 5), "ä…äää");
    }

    #[test]
    fn folder_names_come_from_the_last_component() {
        assert_eq!(folder_name(Path::new("/work/agent-03")), "agent-03");
        assert_eq!(folder_name(Path::new("/")), "/");
    }
}
