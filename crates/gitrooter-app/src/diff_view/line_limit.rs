pub const MAX_DISPLAY_CHARS: usize = 2_000;
pub const MAX_SEGMENTS: usize = 512;

pub fn is_long_line(text: &str) -> bool {
    text.len() > MAX_DISPLAY_CHARS && text.chars().nth(MAX_DISPLAY_CHARS).is_some()
}

pub fn displayed_part(text: &str) -> (&str, Option<usize>) {
    if !is_long_line(text) {
        return (text, None);
    }
    let end = text
        .char_indices()
        .nth(MAX_DISPLAY_CHARS)
        .map_or(text.len(), |(index, _)| index);
    (&text[..end], Some(text.chars().count()))
}

pub fn truncation_marker(chars: usize) -> String {
    format!(" … line truncated ({chars} chars)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_lines_are_shown_whole() {
        let text = "x".repeat(MAX_DISPLAY_CHARS);
        assert!(!is_long_line(&text));
        assert_eq!(displayed_part(&text), (text.as_str(), None));
    }

    #[test]
    fn long_lines_are_cut_on_a_char_boundary() {
        let text = "é".repeat(MAX_DISPLAY_CHARS + 5);
        assert!(is_long_line(&text));
        let (shown, total) = displayed_part(&text);
        assert_eq!(shown.chars().count(), MAX_DISPLAY_CHARS);
        assert_eq!(total, Some(MAX_DISPLAY_CHARS + 5));
        assert!(!is_long_line(&"é".repeat(MAX_DISPLAY_CHARS)));
        assert_eq!(truncation_marker(12), " … line truncated (12 chars)");
    }
}
