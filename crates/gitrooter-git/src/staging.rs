use std::path::Path;

use crate::write::split_nul;
use crate::{Error, Repository, Result};

const GIT_FOLDER: &str = ".git";

impl Repository {
    pub fn stage_paths<S: AsRef<str>>(&self, paths: &[S]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        self.write_git_to_paths(&["add", "-A"], paths)
    }

    pub fn unstage_paths<S: AsRef<str>>(&self, paths: &[S]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        self.write_git_to_paths(&["reset", "-q"], paths)
    }

    pub fn stage_all(&self) -> Result<()> {
        self.write_git(["add", "-A"])?;
        Ok(())
    }

    pub fn unstage_all(&self) -> Result<()> {
        self.write_git(["reset", "-q"])?;
        Ok(())
    }

    pub fn stage_patch(&self, patch: impl AsRef<[u8]>) -> Result<()> {
        self.apply_patch(&["--cached"], patch.as_ref())
    }

    pub fn unstage_patch(&self, patch: impl AsRef<[u8]>) -> Result<()> {
        self.apply_patch(&["--cached", "--reverse"], patch.as_ref())
    }

    pub fn discard_patch(&self, patch: impl AsRef<[u8]>) -> Result<()> {
        self.apply_patch(&["--reverse"], patch.as_ref())
    }

    pub fn discard_paths<S: AsRef<str>>(&self, paths: &[S]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        self.check_repositories(paths)?;
        let intended = split_nul(&self.write_git_in_groups(
            &[
                "diff",
                "--name-only",
                "--no-ext-diff",
                "--no-renames",
                "--diff-filter=A",
                "-z",
            ],
            paths,
        )?);
        if !intended.is_empty() {
            self.write_git_to_paths(&["reset", "-q"], &intended)?;
            self.write_git_in_groups(&["clean", "-f", "-x", "-q"], &intended)?;
        }
        let tracked = split_nul(&self.write_git_in_groups(&["ls-files", "-z"], paths)?);
        self.check_places(&tracked)?;
        if !tracked.is_empty() {
            self.write_git_to_paths(&["checkout", "-q"], &tracked)?;
        }
        self.write_git_in_groups(&["clean", "-f", "-d", "-q"], paths)?;
        Ok(())
    }

    fn check_repositories<S: AsRef<str>>(&self, paths: &[S]) -> Result<()> {
        let work_dir = self.work_dir()?;
        for path in paths {
            let path = path.as_ref().trim_end_matches('/');
            if !path.is_empty() && work_dir.join(path).join(GIT_FOLDER).exists() {
                return Err(Error::CannotDiscardRepository {
                    path: path.to_owned(),
                });
            }
        }
        Ok(())
    }

    fn check_places(&self, tracked: &[String]) -> Result<()> {
        let work_dir = self.work_dir()?;
        for path in tracked {
            if let Some(blocking) = in_the_way(&work_dir, path) {
                return Err(Error::InTheWay {
                    path: path.clone(),
                    blocking,
                });
            }
        }
        Ok(())
    }

    fn apply_patch(&self, options: &[&str], patch: &[u8]) -> Result<()> {
        let mut args = vec!["apply"];
        args.extend_from_slice(options);
        args.extend(["--recount", "--unidiff-zero", "--whitespace=nowarn", "-"]);
        self.write_git_with_input(args, Some(patch))?;
        Ok(())
    }
}

fn in_the_way(work_dir: &Path, path: &str) -> Option<String> {
    let parents = path.match_indices('/').map(|(end, _)| &path[..end]);
    for parent in parents {
        match std::fs::symlink_metadata(work_dir.join(parent)) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Some(parent.to_owned()),
            Err(_) => return None,
        }
    }
    let full = work_dir.join(path);
    let is_folder = std::fs::symlink_metadata(&full).is_ok_and(|metadata| metadata.is_dir());
    let has_files = is_folder
        && !full.join(GIT_FOLDER).exists()
        && std::fs::read_dir(&full).is_ok_and(|mut entries| entries.next().is_some());
    has_files.then(|| path.to_owned())
}
