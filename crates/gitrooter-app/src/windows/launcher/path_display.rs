use std::path::Path;

const ELLIPSIS: char = '…';
const NOTICE_PATH_CHARS: usize = 44;

pub fn notice_path(path: &Path) -> String {
    middle_truncate(&path.display().to_string(), NOTICE_PATH_CHARS)
}

pub fn middle_truncate(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    if max_chars == 0 {
        return String::new();
    }
    let kept = max_chars - 1;
    let head = kept / 2;
    let tail = kept - head;
    let mut truncated: String = text.chars().take(head).collect();
    truncated.push(ELLIPSIS);
    truncated.extend(text.chars().skip(count - tail));
    truncated
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_unchanged() {
        assert_eq!(middle_truncate("D:\\repos\\app", 40), "D:\\repos\\app");
        assert_eq!(middle_truncate("abcdef", 6), "abcdef");
    }

    #[test]
    fn long_text_keeps_both_ends() {
        let truncated = middle_truncate("D:\\SoftwareDevelopment\\Projects\\GitRooter", 20);
        assert_eq!(truncated.chars().count(), 20);
        assert_eq!(truncated, "D:\\Softwa…\\GitRooter");
    }

    #[test]
    fn tail_gets_the_extra_character() {
        assert_eq!(middle_truncate("abcdefghij", 6), "ab…hij");
        assert_eq!(middle_truncate("abcdefghij", 7), "abc…hij");
    }

    #[test]
    fn multibyte_characters_are_counted_once() {
        assert_eq!(middle_truncate("ééééééééé", 5), "éé…éé");
    }

    #[test]
    fn notice_paths_are_shortened() {
        let path = Path::new("C:\\")
            .join("very-long-folder-name".repeat(4))
            .join("repo");
        let notice = notice_path(&path);
        assert_eq!(notice.chars().count(), NOTICE_PATH_CHARS);
        assert!(notice.ends_with("\\repo") || notice.ends_with("/repo"));
    }

    #[test]
    fn tiny_limits_still_work() {
        assert_eq!(middle_truncate("abcdef", 1), "…");
        assert_eq!(middle_truncate("abcdef", 0), "");
    }
}
