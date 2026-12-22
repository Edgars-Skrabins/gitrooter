use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use ignore::gitignore::{Gitignore, GitignoreBuilder, gitconfig_excludes_path};
use ignore::{DirEntry, Match, WalkBuilder};

pub(crate) const GITIGNORE: &str = ".gitignore";

#[derive(Debug, Clone)]
pub(crate) struct IgnoreRules {
    work_dir: PathBuf,
    nested: Vec<Gitignore>,
    exclude: Gitignore,
    global: Gitignore,
}

impl IgnoreRules {
    pub(crate) fn load(work_dir: &Path, exclude_files: &[PathBuf]) -> IgnoreRules {
        let mut nested: Vec<Gitignore> = find_gitignore_files(work_dir)
            .iter()
            .map(|file| Gitignore::new(file).0)
            .filter(|matcher| !matcher.is_empty())
            .collect();
        nested.sort_by_key(|matcher| Reverse(matcher.path().components().count()));
        let global_files: Vec<PathBuf> = gitconfig_excludes_path().into_iter().collect();
        IgnoreRules {
            work_dir: work_dir.to_path_buf(),
            nested,
            exclude: build_matcher(work_dir, exclude_files),
            global: build_matcher(work_dir, &global_files),
        }
    }

    pub(crate) fn is_ignored(&self, path: &Path, is_dir: bool) -> bool {
        let Ok(relative) = path.strip_prefix(&self.work_dir) else {
            return false;
        };
        let mut current = self.work_dir.clone();
        let mut components = relative.components().peekable();
        while let Some(component) = components.next() {
            current.push(component);
            let is_last = components.peek().is_none();
            if self.matches(&current, !is_last || is_dir) {
                return true;
            }
        }
        false
    }

    fn matches(&self, path: &Path, is_dir: bool) -> bool {
        let nested = self
            .nested
            .iter()
            .filter(|matcher| path.starts_with(matcher.path()) && path != matcher.path());
        for matcher in nested.chain([&self.exclude, &self.global]) {
            match matcher.matched(path, is_dir) {
                Match::None => {}
                Match::Ignore(_) => return true,
                Match::Whitelist(_) => return false,
            }
        }
        false
    }
}

fn build_matcher(root: &Path, files: &[PathBuf]) -> Gitignore {
    let mut builder = GitignoreBuilder::new(root);
    for file in files.iter().filter(|file| file.is_file()) {
        builder.add(file);
    }
    builder.build().unwrap_or_else(|_| Gitignore::empty())
}

pub(crate) fn contains_gitignore(folder: &Path) -> bool {
    gitignore_files(folder).next().is_some()
}

fn find_gitignore_files(work_dir: &Path) -> Vec<PathBuf> {
    gitignore_files(work_dir).collect()
}

fn gitignore_files(work_dir: &Path) -> impl Iterator<Item = PathBuf> {
    WalkBuilder::new(work_dir)
        .hidden(false)
        .ignore(false)
        .parents(false)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != ".git" && !is_nested_repository(entry))
        .build()
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry.file_name() == GITIGNORE && entry.file_type().is_some_and(|kind| kind.is_file())
        })
        .map(DirEntry::into_path)
}

fn is_nested_repository(entry: &DirEntry) -> bool {
    entry.depth() > 0
        && entry.file_type().is_some_and(|kind| kind.is_dir())
        && entry.path().join(".git").exists()
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn write(root: &Path, path: &str, contents: &str) {
        let full = root.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, contents).unwrap();
    }

    #[test]
    fn applies_nested_gitignore_files_with_precedence() {
        let dir = TempDir::new().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        write(&root, ".gitignore", "*.log\nbuild/\n");
        write(&root, "keep/.gitignore", "!important.log\n");
        let rules = IgnoreRules::load(&root, &[]);
        assert!(rules.is_ignored(&root.join("debug.log"), false));
        assert!(rules.is_ignored(&root.join("deep/trace.log"), false));
        assert!(rules.is_ignored(&root.join("build"), true));
        assert!(rules.is_ignored(&root.join("build/out/app.bin"), false));
        assert!(!rules.is_ignored(&root.join("keep/important.log"), false));
        assert!(rules.is_ignored(&root.join("keep/other.log"), false));
        assert!(!rules.is_ignored(&root.join("src/main.rs"), false));
        assert!(!rules.is_ignored(&root.join("build.rs"), false));
    }

    #[test]
    fn reads_exclude_files() {
        let dir = TempDir::new().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        write(&root, "exclude", "secret.txt\n");
        let rules = IgnoreRules::load(&root, &[root.join("exclude"), root.join("missing")]);
        assert!(rules.is_ignored(&root.join("secret.txt"), false));
        assert!(!rules.is_ignored(&root.join("public.txt"), false));
    }

    #[test]
    fn skips_gitignore_files_of_nested_repositories() {
        let dir = TempDir::new().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        write(&root, "nested/.git/HEAD", "ref: refs/heads/main\n");
        write(&root, "nested/.gitignore", "*.txt\n");
        let rules = IgnoreRules::load(&root, &[]);
        assert!(!rules.is_ignored(&root.join("nested/notes.txt"), false));
    }

    #[test]
    fn ignores_paths_outside_the_work_dir() {
        let dir = TempDir::new().unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap();
        write(&root, "repo/.gitignore", "*\n");
        let rules = IgnoreRules::load(&root.join("repo"), &[]);
        assert!(!rules.is_ignored(&root.join("other/file.txt"), false));
    }
}
