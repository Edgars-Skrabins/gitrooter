use std::path::Path;

use crate::text::lossy;
use crate::{ChangeKind, CommitId, Error, Repository, Result, Signature, Timestamp};

const RECORD: u8 = 0x1e;
const FIELD: char = '\x1f';
const FORMAT: &str = "--format=%x1e%H%x1f%an%x1f%ae%x1f%at%x1f%ad%x1f%s";
const NO_COMMITS: [&str; 2] = ["does not have any commits yet", "bad default revision"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileCommit {
    pub id: CommitId,
    pub author: Signature,
    pub subject: String,
    pub path: String,
    pub previous_path: Option<String>,
    pub change: ChangeKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileHistory {
    pub commits: Vec<FileCommit>,
    pub has_more: bool,
}

impl Repository {
    pub fn file_history(
        &self,
        folder: &Path,
        revision: Option<&CommitId>,
        path: &str,
        limit: usize,
    ) -> Result<FileHistory> {
        let count = format!("--max-count={}", limit.saturating_add(1));
        let mut args = vec![
            "log",
            "--follow",
            "-M",
            "-z",
            "--name-status",
            "--date=format:%z",
            FORMAT,
            &count,
        ];
        args.extend(revision.map(CommitId::as_str));
        args.extend(["--", path]);
        let output = match self.cli().run(folder, args) {
            Err(Error::GitFailed { stderr, .. })
                if NO_COMMITS.iter().any(|text| stderr.contains(text)) =>
            {
                return Ok(FileHistory::default());
            }
            output => output?,
        };
        let mut commits = parse_history(&output)?;
        if commits.is_empty()
            && revision.is_none()
            && let Some(committed) = self.committed_path(folder, path)?
        {
            return self.file_history(folder, revision, &committed, limit);
        }
        let has_more = commits.len() > limit;
        commits.truncate(limit);
        Ok(FileHistory { commits, has_more })
    }

    fn committed_path(&self, folder: &Path, path: &str) -> Result<Option<String>> {
        let output = self.cli().run(
            folder,
            [
                "diff",
                "-z",
                "-M",
                "--diff-filter=R",
                "--name-status",
                "HEAD",
            ],
        )?;
        let mut fields = output.split(|byte| *byte == 0);
        while let (Some(_), Some(old), Some(new)) = (fields.next(), fields.next(), fields.next()) {
            if new == path.as_bytes() {
                return Ok(Some(lossy(old)));
            }
        }
        Ok(None)
    }
}

fn parse_history(output: &[u8]) -> Result<Vec<FileCommit>> {
    output
        .split(|byte| *byte == RECORD)
        .filter(|record| record.iter().any(|byte| *byte != 0))
        .map(parse_commit)
        .filter_map(Result::transpose)
        .collect()
}

fn parse_commit(record: &[u8]) -> Result<Option<FileCommit>> {
    let mut parts = record.split(|byte| *byte == 0);
    let header = lossy(parts.next().unwrap_or_default());
    let fields: Vec<&str> = header.splitn(6, FIELD).collect();
    let [id, name, email, seconds, offset, subject] = fields[..] else {
        return Err(Error::UnexpectedOutput {
            message: header.clone(),
        });
    };
    let mut changes = parts.map(|part| part.trim_ascii_start());
    let Some(status) = changes.next().filter(|status| !status.is_empty()) else {
        return Ok(None);
    };
    let change = ChangeKind::from_letter(status[0]);
    let first = changes.next().map(lossy).unwrap_or_default();
    let (path, previous_path) = match change {
        ChangeKind::Renamed | ChangeKind::Copied => {
            let new = changes.next().map(lossy).unwrap_or_default();
            (new, Some(first))
        }
        _ => (first, None),
    };
    Ok(Some(FileCommit {
        id: id.parse()?,
        author: Signature {
            name: name.to_owned(),
            email: email.to_owned(),
            time: Timestamp {
                seconds: seconds.parse().unwrap_or_default(),
                offset_seconds: offset_seconds(offset),
            },
        },
        subject: subject.to_owned(),
        path,
        previous_path,
        change,
    }))
}

pub(crate) fn offset_seconds(text: &str) -> i32 {
    let value: i32 = text.parse().unwrap_or_default();
    (value / 100 * 60 + value % 100) * 60
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_become_seconds() {
        assert_eq!(offset_seconds("+0530"), 19_800);
        assert_eq!(offset_seconds("-0730"), -27_000);
        assert_eq!(offset_seconds(""), 0);
    }
}
