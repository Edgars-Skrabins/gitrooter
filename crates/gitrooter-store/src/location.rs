use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RepositoryLocation {
    pub root: PathBuf,
    pub common_dir: Option<PathBuf>,
}

pub(crate) fn locate_repository(path: &Path) -> io::Result<RepositoryLocation> {
    let path = dunce::canonicalize(path)?;
    let dot_git = path.join(".git");
    if dot_git.is_dir() {
        let common_dir = dunce::canonicalize(&dot_git)?;
        return Ok(RepositoryLocation {
            root: path,
            common_dir: Some(common_dir),
        });
    }
    if dot_git.is_file() {
        if let Some(common_dir) = linked_common_dir(&path, &dot_git) {
            return Ok(RepositoryLocation {
                root: main_root(&common_dir),
                common_dir: Some(common_dir),
            });
        }
        return Ok(RepositoryLocation {
            root: path,
            common_dir: None,
        });
    }
    if path.join("HEAD").is_file() && path.join("objects").is_dir() {
        return Ok(RepositoryLocation {
            common_dir: Some(path.clone()),
            root: path,
        });
    }
    Ok(RepositoryLocation {
        root: path,
        common_dir: None,
    })
}

fn linked_common_dir(worktree: &Path, dot_git: &Path) -> Option<PathBuf> {
    let content = fs::read_to_string(dot_git).ok()?;
    let git_dir = content
        .lines()
        .find_map(|line| line.strip_prefix("gitdir:"))?;
    let git_dir = worktree.join(git_dir.trim());
    let common = fs::read_to_string(git_dir.join("commondir")).ok()?;
    dunce::canonicalize(git_dir.join(common.trim())).ok()
}

fn main_root(common_dir: &Path) -> PathBuf {
    match (common_dir.file_name(), common_dir.parent()) {
        (Some(name), Some(parent)) if name == ".git" => parent.to_path_buf(),
        _ => common_dir.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn canonical(path: &Path) -> PathBuf {
        dunce::canonicalize(path).unwrap()
    }

    fn fake_main(dir: &Path) -> PathBuf {
        let main = dir.join("main");
        fs::create_dir_all(main.join(".git").join("objects")).unwrap();
        fs::write(main.join(".git").join("HEAD"), "ref: refs/heads/main\n").unwrap();
        main
    }

    fn fake_worktree(main: &Path, worktree: &Path, name: &str, gitdir: &str) {
        let admin = main.join(".git").join("worktrees").join(name);
        fs::create_dir_all(&admin).unwrap();
        fs::write(admin.join("commondir"), "../..\n").unwrap();
        fs::create_dir_all(worktree).unwrap();
        fs::write(worktree.join(".git"), format!("gitdir: {gitdir}\n")).unwrap();
    }

    #[test]
    fn main_repository_resolves_to_itself() {
        let dir = TempDir::new().unwrap();
        let main = fake_main(dir.path());
        let location = locate_repository(&main).unwrap();
        assert_eq!(location.root, canonical(&main));
        assert_eq!(location.common_dir, Some(canonical(&main.join(".git"))));
    }

    #[test]
    fn linked_worktree_with_absolute_gitdir_resolves_to_main() {
        let dir = TempDir::new().unwrap();
        let main = fake_main(dir.path());
        let worktree = dir.path().join("feature");
        let admin = main.join(".git").join("worktrees").join("feature");
        fake_worktree(&main, &worktree, "feature", &admin.to_string_lossy());
        let location = locate_repository(&worktree).unwrap();
        assert_eq!(location.root, canonical(&main));
        assert_eq!(location.common_dir, Some(canonical(&main.join(".git"))));
    }

    #[test]
    fn linked_worktree_with_relative_gitdir_resolves_to_main() {
        let dir = TempDir::new().unwrap();
        let main = fake_main(dir.path());
        let worktree = dir.path().join("relative");
        fake_worktree(
            &main,
            &worktree,
            "relative",
            "../main/.git/worktrees/relative",
        );
        let location = locate_repository(&worktree).unwrap();
        assert_eq!(location.root, canonical(&main));
    }

    #[test]
    fn gitdir_file_without_commondir_stays_separate() {
        let dir = TempDir::new().unwrap();
        let module = dir.path().join("module");
        let git_dir = dir.path().join("modules").join("module");
        fs::create_dir_all(&git_dir).unwrap();
        fs::create_dir_all(&module).unwrap();
        fs::write(
            module.join(".git"),
            format!("gitdir: {}\n", git_dir.to_string_lossy()),
        )
        .unwrap();
        let location = locate_repository(&module).unwrap();
        assert_eq!(location.root, canonical(&module));
        assert_eq!(location.common_dir, None);
    }

    #[test]
    fn bare_repository_is_its_own_common_dir() {
        let dir = TempDir::new().unwrap();
        let bare = dir.path().join("bare.git");
        fs::create_dir_all(bare.join("objects")).unwrap();
        fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let location = locate_repository(&bare).unwrap();
        assert_eq!(location.root, canonical(&bare));
        assert_eq!(location.common_dir, Some(canonical(&bare)));
    }

    #[test]
    fn missing_path_is_an_error() {
        let dir = TempDir::new().unwrap();
        assert!(locate_repository(&dir.path().join("absent")).is_err());
    }
}
