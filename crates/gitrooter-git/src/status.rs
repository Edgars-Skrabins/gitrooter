use crate::text::lossy;
use crate::{CommitId, Error, Repository, Result};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkingStatus {
    pub branch: Option<String>,
    pub head: Option<CommitId>,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub files: Vec<FileStatus>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStatus {
    pub path: String,
    pub original_path: Option<String>,
    pub index: FileState,
    pub work_tree: FileState,
    pub is_conflicted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileState {
    Unmodified,
    Modified,
    TypeChanged,
    Added,
    Deleted,
    Renamed,
    Copied,
    Unmerged,
    Untracked,
    Ignored,
}

impl FileState {
    fn from_code(code: u8) -> FileState {
        match code {
            b'M' => FileState::Modified,
            b'T' => FileState::TypeChanged,
            b'A' => FileState::Added,
            b'D' => FileState::Deleted,
            b'R' => FileState::Renamed,
            b'C' => FileState::Copied,
            b'U' => FileState::Unmerged,
            b'?' => FileState::Untracked,
            b'!' => FileState::Ignored,
            _ => FileState::Unmodified,
        }
    }
}

impl Repository {
    pub fn status(&self) -> Result<WorkingStatus> {
        let work_dir = self.work_dir()?;
        let output = self.cli().run(
            &work_dir,
            [
                "status",
                "--porcelain=v2",
                "-z",
                "--branch",
                "--untracked-files=all",
            ],
        )?;
        parse_status(&output)
    }
}

fn parse_status(output: &[u8]) -> Result<WorkingStatus> {
    let mut status = WorkingStatus::default();
    let mut records = output
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty());
    let unexpected = |record: &[u8]| Error::UnexpectedOutput {
        message: lossy(record),
    };
    while let Some(record) = records.next() {
        match record[0] {
            b'#' => parse_header(&lossy(record), &mut status),
            b'1' => {
                let fields: Vec<&[u8]> = record.splitn(9, |byte| *byte == b' ').collect();
                let [_, codes, .., path] = fields.as_slice() else {
                    return Err(unexpected(record));
                };
                status.files.push(changed_file(codes, path, None, false)?);
            }
            b'2' => {
                let fields: Vec<&[u8]> = record.splitn(10, |byte| *byte == b' ').collect();
                let [_, codes, .., path] = fields.as_slice() else {
                    return Err(unexpected(record));
                };
                let original = records.next().ok_or_else(|| unexpected(record))?;
                status
                    .files
                    .push(changed_file(codes, path, Some(lossy(original)), false)?);
            }
            b'u' => {
                let fields: Vec<&[u8]> = record.splitn(11, |byte| *byte == b' ').collect();
                let [_, codes, .., path] = fields.as_slice() else {
                    return Err(unexpected(record));
                };
                status.files.push(changed_file(codes, path, None, true)?);
            }
            b'?' | b'!' => {
                let state = FileState::from_code(record[0]);
                status.files.push(FileStatus {
                    path: lossy(record.get(2..).ok_or_else(|| unexpected(record))?),
                    original_path: None,
                    index: state,
                    work_tree: state,
                    is_conflicted: false,
                });
            }
            _ => return Err(unexpected(record)),
        }
    }
    Ok(status)
}

fn parse_header(header: &str, status: &mut WorkingStatus) {
    let Some(header) = header.strip_prefix("# ") else {
        return;
    };
    let (key, value) = header.split_once(' ').unwrap_or((header, ""));
    match key {
        "branch.oid" => status.head = value.parse().ok(),
        "branch.head" => status.branch = (value != "(detached)").then(|| value.to_owned()),
        "branch.upstream" => status.upstream = Some(value.to_owned()),
        "branch.ab" => {
            for count in value.split(' ') {
                if let Some(ahead) = count.strip_prefix('+') {
                    status.ahead = ahead.parse().unwrap_or(0);
                } else if let Some(behind) = count.strip_prefix('-') {
                    status.behind = behind.parse().unwrap_or(0);
                }
            }
        }
        _ => {}
    }
}

fn changed_file(
    codes: &[u8],
    path: &[u8],
    original_path: Option<String>,
    is_conflicted: bool,
) -> Result<FileStatus> {
    let [index, work_tree] = codes else {
        return Err(Error::UnexpectedOutput {
            message: lossy(codes),
        });
    };
    Ok(FileStatus {
        path: lossy(path),
        original_path,
        index: FileState::from_code(*index),
        work_tree: FileState::from_code(*work_tree),
        is_conflicted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_branch_headers() {
        let output = b"# branch.oid 0123456789abcdef0123456789abcdef01234567\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -3\0";
        let status = parse_status(output).unwrap();
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert_eq!(status.upstream.as_deref(), Some("origin/main"));
        assert_eq!((status.ahead, status.behind), (2, 3));
        assert!(status.head.is_some());
    }

    #[test]
    fn parses_initial_and_detached_headers() {
        let status = parse_status(b"# branch.oid (initial)\0# branch.head (detached)\0").unwrap();
        assert_eq!(status.branch, None);
        assert_eq!(status.head, None);
    }

    #[test]
    fn parses_entries() {
        let output = b"1 .M N... 100644 100644 100644 aaa aaa dir/a file.txt\x002 R. N... 100644 100644 100644 bbb bbb R100 new.txt\0old.txt\0u UU N... 100644 100644 100644 100644 c1 c2 c3 conflict.txt\0? untracked file.txt\0";
        let status = parse_status(output).unwrap();
        assert_eq!(status.files.len(), 4);
        assert_eq!(status.files[0].path, "dir/a file.txt");
        assert_eq!(status.files[0].index, FileState::Unmodified);
        assert_eq!(status.files[0].work_tree, FileState::Modified);
        assert_eq!(status.files[1].index, FileState::Renamed);
        assert_eq!(status.files[1].original_path.as_deref(), Some("old.txt"));
        assert!(status.files[2].is_conflicted);
        assert_eq!(status.files[2].index, FileState::Unmerged);
        assert_eq!(status.files[3].path, "untracked file.txt");
        assert_eq!(status.files[3].work_tree, FileState::Untracked);
    }
}
