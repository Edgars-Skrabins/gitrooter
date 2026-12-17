use std::path::{Path, PathBuf};

use gitrooter_git::{GitCli, Head, Repository};

use super::repository_rows::RepositoryDetails;

const WORKTREES_DIR: &str = "worktrees";

pub fn repository_root(path: &Path, cli: &GitCli) -> gitrooter_git::Result<PathBuf> {
    let info = Repository::open_with_cli(path, cli.clone())?.info()?;
    Ok(info.work_dir.unwrap_or(info.common_dir))
}

pub fn initialize(path: &Path, cli: &GitCli) -> gitrooter_git::Result<PathBuf> {
    let info = Repository::init_with_cli(path, cli.clone())?.info()?;
    Ok(info.work_dir.unwrap_or(info.common_dir))
}

pub fn load_details(path: &Path, cli: &GitCli) -> RepositoryDetails {
    if !path.exists() {
        return RepositoryDetails {
            branch: None,
            worktrees: 0,
            missing: true,
        };
    }
    let info =
        Repository::open_with_cli(path, cli.clone()).and_then(|repository| repository.info());
    match info {
        Ok(info) => RepositoryDetails {
            branch: Some(head_label(&info.head)),
            worktrees: count_worktrees(&info.common_dir, info.is_bare),
            missing: false,
        },
        Err(error) => {
            tracing::debug!(%error, path = %path.display(), "could not read repository details");
            RepositoryDetails {
                branch: None,
                worktrees: 0,
                missing: false,
            }
        }
    }
}

pub fn count_worktrees(common_dir: &Path, bare: bool) -> usize {
    let linked = std::fs::read_dir(common_dir.join(WORKTREES_DIR))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                .count()
        })
        .unwrap_or(0);
    linked + usize::from(!bare)
}

fn head_label(head: &Head) -> String {
    match head {
        Head::Branch(name) | Head::Unborn(name) => name.clone(),
        Head::Detached(id) => id.short().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use tempfile::TempDir;

    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("git must be installed");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn cli() -> GitCli {
        GitCli::locate().unwrap()
    }

    fn canonical(path: &Path) -> PathBuf {
        dunce::canonicalize(path).unwrap()
    }

    fn repository(dir: &TempDir) -> PathBuf {
        let main = dir.path().join("project");
        std::fs::create_dir_all(&main).unwrap();
        git(&main, &["init", "--quiet"]);
        git(
            &main,
            &["commit", "--quiet", "--allow-empty", "-m", "initial"],
        );
        main
    }

    #[test]
    fn details_report_branch_and_worktrees() {
        let dir = TempDir::new().unwrap();
        let main = repository(&dir);
        git(
            &main,
            &["worktree", "add", "--quiet", "-b", "one", "../one"],
        );
        git(
            &main,
            &["worktree", "add", "--quiet", "-b", "two", "../two"],
        );
        let details = load_details(&main, &cli());
        assert_eq!(
            details,
            RepositoryDetails {
                branch: Some("main".to_string()),
                worktrees: 3,
                missing: false,
            }
        );
    }

    #[test]
    fn missing_folders_are_reported() {
        let dir = TempDir::new().unwrap();
        let details = load_details(&dir.path().join("gone"), &cli());
        assert!(details.missing);
        assert_eq!(details.branch, None);
    }

    #[test]
    fn root_of_a_subfolder_is_the_work_tree() {
        let dir = TempDir::new().unwrap();
        let main = repository(&dir);
        let nested = main.join("src").join("deep");
        std::fs::create_dir_all(&nested).unwrap();
        let root = repository_root(&nested, &cli()).unwrap();
        assert_eq!(canonical(&root), canonical(&main));
    }

    #[test]
    fn plain_folders_are_not_repositories() {
        let dir = TempDir::new().unwrap();
        let plain = dir.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert!(repository_root(&plain, &cli()).is_err());
    }

    #[test]
    fn initialize_creates_a_repository() {
        let dir = TempDir::new().unwrap();
        let target = dir.path().join("fresh");
        let root = initialize(&target, &cli()).unwrap();
        assert_eq!(canonical(&root), canonical(&target));
        let details = load_details(&target, &cli());
        assert!(details.branch.is_some());
        assert_eq!(details.worktrees, 1);
    }

    #[test]
    fn bare_repositories_count_only_linked_worktrees() {
        let dir = TempDir::new().unwrap();
        let common = dir.path().join("bare.git");
        std::fs::create_dir_all(common.join(WORKTREES_DIR).join("feature")).unwrap();
        assert_eq!(count_worktrees(&common, true), 1);
        assert_eq!(count_worktrees(&dir.path().join("none"), false), 1);
    }
}
