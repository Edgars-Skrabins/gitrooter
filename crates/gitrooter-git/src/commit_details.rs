use crate::text::lossy;
use crate::{ChangeKind, CommitId, Error, Repository, Result, Signature};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitDetails {
    pub id: CommitId,
    pub message: String,
    pub author: Signature,
    pub committer: Signature,
    pub parents: Vec<CommitId>,
    pub files: Vec<ChangedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: ChangeKind,
    pub is_binary: bool,
    pub additions: usize,
    pub deletions: usize,
}

struct RawChange {
    path: String,
    old_path: Option<String>,
    status: ChangeKind,
}

struct LineCounts {
    is_binary: bool,
    additions: usize,
    deletions: usize,
}

impl Repository {
    pub fn commit_details(&self, id: &CommitId) -> Result<CommitDetails> {
        let repo = self.gix();
        let not_found = || Error::InvalidRevision {
            revision: id.to_string(),
        };
        let commit = repo
            .find_commit(id.to_object_id()?)
            .map_err(|_| not_found())?;
        let parents: Vec<CommitId> = commit
            .parent_ids()
            .map(|parent| CommitId::from_object_id(parent.detach()))
            .collect();
        let mut args = vec![
            "diff-tree".to_owned(),
            "-r".to_owned(),
            "-M".to_owned(),
            "--raw".to_owned(),
            "--numstat".to_owned(),
            "-z".to_owned(),
            "--no-commit-id".to_owned(),
        ];
        match parents.first() {
            Some(parent) => args.push(parent.to_string()),
            None => args.push("--root".to_owned()),
        }
        args.push(id.to_string());
        let output = self.run_git(&args)?;
        Ok(CommitDetails {
            id: id.clone(),
            message: lossy(commit.message_raw()?).trim_end().to_owned(),
            author: Signature::from_ref(&commit.author()?),
            committer: Signature::from_ref(&commit.committer()?),
            parents,
            files: parse_changed_files(&output)?,
        })
    }
}

fn parse_changed_files(output: &[u8]) -> Result<Vec<ChangedFile>> {
    let mut tokens = output
        .split(|byte| *byte == 0)
        .filter(|token| !token.is_empty());
    let mut raw = Vec::new();
    let mut counts = Vec::new();
    let unexpected = || Error::UnexpectedOutput {
        message: lossy(output),
    };
    while let Some(token) = tokens.next() {
        if let Some(record) = token.strip_prefix(b":") {
            let status_field = record
                .split(|byte| *byte == b' ')
                .nth(4)
                .ok_or_else(unexpected)?;
            let status = ChangeKind::from_letter(*status_field.first().ok_or_else(unexpected)?);
            let first = lossy(tokens.next().ok_or_else(unexpected)?);
            let change = if matches!(status, ChangeKind::Renamed | ChangeKind::Copied) {
                RawChange {
                    path: lossy(tokens.next().ok_or_else(unexpected)?),
                    old_path: Some(first),
                    status,
                }
            } else {
                RawChange {
                    path: first,
                    old_path: None,
                    status,
                }
            };
            raw.push(change);
        } else {
            let mut fields = token.splitn(3, |byte| *byte == b'\t');
            let additions = fields.next().ok_or_else(unexpected)?;
            let deletions = fields.next().ok_or_else(unexpected)?;
            if fields.next().is_none_or(|path| path.is_empty()) {
                tokens.next();
                tokens.next();
            }
            let parse = |value: &[u8]| std::str::from_utf8(value).ok()?.parse::<usize>().ok();
            counts.push(LineCounts {
                is_binary: additions == b"-" || deletions == b"-",
                additions: parse(additions).unwrap_or(0),
                deletions: parse(deletions).unwrap_or(0),
            });
        }
    }
    Ok(raw
        .into_iter()
        .enumerate()
        .map(|(index, change)| {
            let counts = counts.get(index);
            ChangedFile {
                path: change.path,
                old_path: change.old_path,
                status: change.status,
                is_binary: counts.is_some_and(|counts| counts.is_binary),
                additions: counts.map_or(0, |counts| counts.additions),
                deletions: counts.map_or(0, |counts| counts.deletions),
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_raw_and_numstat_records() {
        let output = b":100644 100644 aaa bbb M\0bin\0:100644 100644 ccc ddd R066\0f.txt\0g.txt\0:000000 100644 000 eee A\0new.txt\0-\t-\tbin\0\x31\t0\t\0f.txt\0g.txt\0\x31\t0\tnew.txt\0";
        let files = parse_changed_files(output).unwrap();
        assert_eq!(files.len(), 3);
        assert_eq!(files[0].path, "bin");
        assert!(files[0].is_binary);
        assert_eq!(files[1].status, ChangeKind::Renamed);
        assert_eq!(files[1].old_path.as_deref(), Some("f.txt"));
        assert_eq!(files[1].path, "g.txt");
        assert_eq!(files[1].additions, 1);
        assert_eq!(files[2].status, ChangeKind::Added);
        assert_eq!(files[2].additions, 1);
        assert_eq!(files[2].deletions, 0);
    }
}
