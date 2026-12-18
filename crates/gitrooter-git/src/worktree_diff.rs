use std::fs::File;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::diff::{diff_options, parse_diff};
use crate::ref_names::check_revision;
use crate::temporary_index::TemporaryIndex;
use crate::text::lossy;
use crate::{Diff, DiffRequest, DiffTarget, Error, GitCli, Repository, Result};

const DIFF_ATTEMPTS: usize = 3;
const ADD_ATTEMPTS: usize = 200;
const LIST_UNTRACKED: &[&str] = &["ls-files", "--others", "--exclude-standard", "-z"];
const ADD_UNTRACKED: &[&str] = &[
    "add",
    "--intent-to-add",
    "--pathspec-from-file=-",
    "--pathspec-file-nul",
];
const UNREADABLE: &str = "the file could not be read";
const NO_COMMIT: &str = "the nested repository has no commit yet";
const ERROR_PREFIXES: &[&str] = &["error: ", "fatal: "];

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum WorktreeDiffMode {
    Uncommitted,
    Against { base_branch: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedFile {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorktreeDiff {
    pub diff: Diff,
    pub skipped: Vec<SkippedFile>,
}

impl Repository {
    pub fn worktree_diff(&self, path: &Path, mode: &WorktreeDiffMode) -> Result<WorktreeDiff> {
        let worktree = self.open_worktree(path)?;
        let work_dir = worktree.work_dir()?;
        let repo = worktree.gix();
        let mut args = diff_options(&DiffRequest::new(DiffTarget::WorkingTree { staged: false }));
        let mut attempts = DIFF_ATTEMPTS;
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
                if repo.rev_parse_single(base_branch.as_str()).is_err() {
                    attempts = 1;
                }
            }
        }
        args.push("--".to_owned());
        loop {
            attempts -= 1;
            let retrying = attempts + 1 < DIFF_ATTEMPTS;
            let result = attempt_diff(&worktree, &work_dir, &args, retrying);
            if result.is_ok() || attempts == 0 {
                return result;
            }
        }
    }
}

fn attempt_diff(
    worktree: &Repository,
    work_dir: &Path,
    args: &[String],
    probe: bool,
) -> Result<WorktreeDiff> {
    let index = TemporaryIndex::of(worktree)?;
    let listed = index.run(worktree.cli(), work_dir, LIST_UNTRACKED, None)?;
    let mut untracked: Vec<&[u8]> = listed
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .collect();
    let mut adding = AddingUntracked {
        cli: worktree.cli(),
        work_dir,
        index: &index,
        attempts: 0,
        skipped: Vec::new(),
    };
    untracked.retain(|path| adding.has_content(path, probe));
    adding.add(&untracked);
    let skipped = adding.skipped;
    let output = index.run(worktree.cli(), work_dir, args, None)?;
    Ok(WorktreeDiff {
        diff: parse_diff(&output),
        skipped,
    })
}

struct AddingUntracked<'a> {
    cli: &'a GitCli,
    work_dir: &'a Path,
    index: &'a TemporaryIndex,
    attempts: usize,
    skipped: Vec<SkippedFile>,
}

impl AddingUntracked<'_> {
    fn add(&mut self, paths: &[&[u8]]) {
        if paths.is_empty() {
            return;
        }
        self.attempts += 1;
        let input = paths.join(&0);
        let Err(error) = self
            .index
            .run(self.cli, self.work_dir, ADD_UNTRACKED, Some(&input))
        else {
            return;
        };
        if paths.len() == 1 || self.attempts >= ADD_ATTEMPTS {
            let reason = failure_reason(&error);
            for path in paths {
                if !self.is_gone(path) {
                    self.skip(path, reason.clone());
                }
            }
            return;
        }
        let (first, second) = paths.split_at(paths.len() / 2);
        self.add(first);
        self.add(second);
    }

    fn has_content(&mut self, path: &[u8], probe: bool) -> bool {
        let full = self.full_path(path);
        if path.ends_with(b"/") {
            let has_commit = gix::open(&full).is_ok_and(|nested| nested.head_id().is_ok());
            if !has_commit {
                self.skip(path, NO_COMMIT.to_owned());
            }
            return has_commit;
        }
        if !probe {
            return true;
        }
        match File::open(&full) {
            Ok(_) => true,
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    self.skip(path, UNREADABLE.to_owned());
                }
                false
            }
        }
    }

    fn is_gone(&self, path: &[u8]) -> bool {
        std::fs::symlink_metadata(self.full_path(path))
            .is_err_and(|error| error.kind() == ErrorKind::NotFound)
    }

    fn full_path(&self, path: &[u8]) -> PathBuf {
        self.work_dir.join(lossy(path))
    }

    fn skip(&mut self, path: &[u8], reason: String) {
        self.skipped.push(SkippedFile {
            path: lossy(path),
            reason,
        });
    }
}

fn failure_reason(error: &Error) -> String {
    let text = match error {
        Error::GitFailed { stderr, .. } => stderr
            .lines()
            .find_map(|line| {
                ERROR_PREFIXES
                    .iter()
                    .find_map(|prefix| line.strip_prefix(prefix))
            })
            .map(str::to_owned),
        _ => None,
    };
    text.unwrap_or_else(|| error.to_string())
}
