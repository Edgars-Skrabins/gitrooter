use std::path::Path;

use crate::path_display::middle_truncate;

const NOTICE_PATH_CHARS: usize = 44;

pub fn notice_path(path: &Path) -> String {
    middle_truncate(&path.display().to_string(), NOTICE_PATH_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notice_paths_are_shortened() {
        let path = Path::new("C:\\")
            .join("very-long-folder-name".repeat(4))
            .join("repo");
        let notice = notice_path(&path);
        assert_eq!(notice.chars().count(), NOTICE_PATH_CHARS);
        assert!(notice.ends_with("\\repo") || notice.ends_with("/repo"));
    }
}
