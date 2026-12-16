use std::collections::hash_map::RandomState;
use std::fs::{File, OpenOptions};
use std::hash::BuildHasher;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::diff::{diff_options, parse_diff};
use crate::ref_names::check_revision;
use crate::{Diff, DiffRequest, DiffTarget, Error, GitCli, Repository, Result};

const INDEX_PREFIX: &str = "gitrooter-index-";
const INDEX_SUFFIX: &str = ".lock";
const CREATE_ATTEMPTS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WorktreeDiffMode {
    Uncommitted,
    Against { base_branch: String },
}

struct TemporaryIndex {
    path: PathBuf,
}

impl TemporaryIndex {
    fn copy_of(index: &Path, dir: &Path) -> Result<TemporaryIndex> {
        let (temporary, mut file) = TemporaryIndex::create(dir)?;
        match File::open(index) {
            Ok(mut source) => {
                std::io::copy(&mut source, &mut file)?;
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                drop(file);
                temporary.remove();
            }
            Err(error) => return Err(error.into()),
        }
        Ok(temporary)
    }

    fn create(dir: &Path) -> Result<(TemporaryIndex, File)> {
        let mut last_error = None;
        for _ in 0..CREATE_ATTEMPTS {
            let name = format!(
                "{INDEX_PREFIX}{:016x}{INDEX_SUFFIX}",
                RandomState::new().hash_one(0u8)
            );
            let path = dir.join(name);
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => return Ok((TemporaryIndex { path }, file)),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => last_error = Some(error),
                Err(error) => return Err(error.into()),
            }
        }
        Err(last_error
            .unwrap_or_else(|| ErrorKind::AlreadyExists.into())
            .into())
    }

    fn remove(&self) {
        let _ = std::fs::remove_file(&self.path);
        let mut lock = self.path.clone().into_os_string();
        lock.push(INDEX_SUFFIX);
        let _ = std::fs::remove_file(lock);
    }
}

impl Drop for TemporaryIndex {
    fn drop(&mut self) {
        self.remove();
    }
}

impl Repository {
    pub fn worktree_diff(&self, path: &Path, mode: &WorktreeDiffMode) -> Result<Diff> {
        let worktree = self.open_worktree(path)?;
        let work_dir = worktree.work_dir()?;
        let repo = worktree.gix();
        let mut args = diff_options(&DiffRequest::new(DiffTarget::WorkingTree { staged: false }));
        match mode {
            WorktreeDiffMode::Uncommitted => {
                let base = match repo.head()?.id() {
                    Some(id) => id.detach(),
                    None => gix::ObjectId::empty_tree(repo.object_hash()),
                };
                args.push(base.to_string());
            }
            WorktreeDiffMode::Against { base_branch } => {
                args.push("--merge-base".to_owned());
                args.push("--end-of-options".to_owned());
                args.push(check_revision(base_branch)?.to_owned());
            }
        }
        args.push("--".to_owned());
        let index = TemporaryIndex::copy_of(&repo.index_path(), repo.git_dir())?;
        run_with_index(
            worktree.cli(),
            &work_dir,
            &index.path,
            &["add", "--intent-to-add", "--", "."],
        )?;
        let output = run_with_index(worktree.cli(), &work_dir, &index.path, &args)?;
        Ok(parse_diff(&output))
    }
}

fn run_with_index<S: AsRef<str>>(
    cli: &GitCli,
    dir: &Path,
    index: &Path,
    args: &[S],
) -> Result<Vec<u8>> {
    let mut command = cli.command(dir);
    command
        .env("GIT_INDEX_FILE", index)
        .args(args.iter().map(AsRef::as_ref));
    let output = command.output()?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    Err(Error::GitFailed {
        args: args.iter().map(|arg| arg.as_ref().to_owned()).collect(),
        code: output.status.code(),
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}
