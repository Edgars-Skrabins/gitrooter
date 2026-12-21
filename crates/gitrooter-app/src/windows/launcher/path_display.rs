use std::path::Path;

use crate::path_display::middle_truncate;

const NOTICE_PATH_CHARS: usize = 44;

pub fn notice_path(path: &Path) -> String {
    middle_truncate(&path.display().to_string(), NOTICE_PATH_CHARS)
}
