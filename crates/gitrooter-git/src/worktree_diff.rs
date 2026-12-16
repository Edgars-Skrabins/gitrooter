use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::diff::{diff_options, parse_diff};
use crate::ref_names::check_revision;
use crate::{Diff, DiffRequest, DiffTarget, Error, GitCli, Repository, Result};

static NEXT_INDEX: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WorktreeDiffMode {
    Uncommitted,
    Against { base_branch: String },
}

struct TemporaryIndex {
    path: PathBuf,
}

impl TemporaryIndex {
    fn copy_of(index: &Path) -> Result<TemporaryIndex> {
        let path = std::env::temp_dir().join(format!(
            "gitrooter-index-{}-{}",
            std::process::id(),
            NEXT_INDEX.fetch_add(1, Ordering::Relaxed)
        ));
        let temporary = TemporaryIndex { path };
        temporary.remove();
        match std::fs::copy(index, &temporary.path) {
            Ok(_) => Ok(temporary),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(temporary),
            Err(error) => Err(error.into()),
        }
    }

    fn remove(&self) {
        let _ = std::fs::remove_file(&self.path);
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
        let index = TemporaryIndex::copy_of(&repo.index_path())?;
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
