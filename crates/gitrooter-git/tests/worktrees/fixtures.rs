use std::ffi::OsStr;
use std::path::Path;

use gitrooter_git::Worktree;

pub fn find<'a>(worktrees: &'a [Worktree], name: &str) -> &'a Worktree {
    worktrees
        .iter()
        .find(|worktree| worktree.path.file_name() == Some(OsStr::new(name)))
        .unwrap_or_else(|| panic!("{name} missing"))
}

pub fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub fn write(dir: &Path, path: &str, contents: &str) {
    let full = dir.join(path);
    if let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(full, contents).unwrap();
}
