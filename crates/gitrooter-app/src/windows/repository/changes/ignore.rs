use std::io;
use std::path::Path;

use crate::windows::repository::changes::file_action::extension;

pub const GITIGNORE: &str = ".gitignore";

pub fn file_pattern(path: &str) -> String {
    format!("/{}", escape(path))
}

pub fn extension_pattern(path: &str) -> Option<String> {
    extension(path).map(|extension| format!("*.{}", escape(extension)))
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for (index, character) in text.char_indices() {
        let leading = index == 0 && matches!(character, '#' | '!');
        if leading || matches!(character, '*' | '?' | '[' | ']' | '\\') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    let trailing = escaped.len() - escaped.trim_end_matches(' ').len();
    if trailing > 0 {
        escaped.truncate(escaped.len() - trailing);
        for _ in 0..trailing {
            escaped.push_str("\\ ");
        }
    }
    escaped
}

pub fn with_pattern(existing: &[u8], pattern: &str) -> Option<Vec<u8>> {
    let present = existing
        .split(|byte| *byte == b'\n')
        .any(|line| line.strip_suffix(b"\r").unwrap_or(line) == pattern.as_bytes());
    if present {
        return None;
    }
    let newline: &[u8] = if existing.windows(2).any(|pair| pair == b"\r\n") {
        b"\r\n"
    } else {
        b"\n"
    };
    let mut contents = existing.to_vec();
    if !contents.is_empty() && !contents.ends_with(b"\n") {
        contents.extend_from_slice(newline);
    }
    contents.extend_from_slice(pattern.as_bytes());
    contents.extend_from_slice(newline);
    Some(contents)
}

pub fn append_pattern(work_dir: &Path, pattern: &str) -> io::Result<bool> {
    let path = work_dir.join(GITIGNORE);
    let existing = match std::fs::read(&path) {
        Ok(existing) => existing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error),
    };
    match with_pattern(&existing, pattern) {
        Some(contents) => std::fs::write(&path, contents).map(|()| true),
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_file_patterns_and_escapes_special_characters() {
        assert_eq!(file_pattern("build/out.log"), "/build/out.log");
        assert_eq!(file_pattern("#notes"), "/\\#notes");
        assert_eq!(file_pattern("a[1]*?.txt"), "/a\\[1\\]\\*\\?.txt");
        assert_eq!(file_pattern("space "), "/space\\ ");
        assert_eq!(file_pattern("naïve file.txt"), "/naïve file.txt");
    }

    #[test]
    fn builds_extension_patterns() {
        assert_eq!(extension_pattern("src/app.log").as_deref(), Some("*.log"));
        assert_eq!(extension_pattern("Makefile"), None);
    }

    #[test]
    fn appends_once_keeping_line_endings() {
        assert_eq!(with_pattern(b"", "*.log").unwrap(), b"*.log\n");
        assert_eq!(
            with_pattern(b"target", "*.log").unwrap(),
            b"target\n*.log\n"
        );
        assert_eq!(
            with_pattern(b"target\r\n", "*.log").unwrap(),
            b"target\r\n*.log\r\n"
        );
        assert_eq!(with_pattern(b"a\n*.log\r\nb\n", "*.log"), None);
    }

    #[test]
    fn writes_the_gitignore_file() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(append_pattern(dir.path(), "/notes.txt").unwrap());
        assert!(!append_pattern(dir.path(), "/notes.txt").unwrap());
        assert!(append_pattern(dir.path(), "*.log").unwrap());
        assert_eq!(
            std::fs::read_to_string(dir.path().join(GITIGNORE)).unwrap(),
            "/notes.txt\n*.log\n"
        );
    }
}
