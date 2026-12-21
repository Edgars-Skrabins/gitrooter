use std::collections::HashMap;
use std::path::Path;

use crate::file_history::offset_seconds;
use crate::text::{lossy, unquote};
use crate::{CommitId, Error, Repository, Result, Signature, Timestamp};

const BINARY_PROBE: usize = 8_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameCommit {
    pub id: Option<CommitId>,
    pub author: Signature,
    pub subject: String,
    pub path: String,
    pub previous: Option<(CommitId, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameLine {
    pub commit: usize,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Blame {
    pub commits: Vec<BlameCommit>,
    pub lines: Vec<BlameLine>,
    pub is_binary: bool,
}

impl Repository {
    pub fn blame(&self, folder: &Path, revision: Option<&CommitId>, path: &str) -> Result<Blame> {
        let mut args = vec!["blame", "--porcelain"];
        args.extend(revision.map(CommitId::as_str));
        args.extend(["--", path]);
        parse_blame(&self.cli().run(folder, args)?)
    }
}

fn parse_blame(output: &[u8]) -> Result<Blame> {
    let mut blame = Blame::default();
    let mut known: HashMap<Vec<u8>, usize> = HashMap::new();
    let mut current = None;
    for line in output.split(|byte| *byte == b'\n') {
        if let Some(text) = line.strip_prefix(b"\t") {
            let commit = current.take().ok_or_else(|| unexpected(line))?;
            let text = text.strip_suffix(b"\r").unwrap_or(text);
            blame.is_binary |= text.iter().take(BINARY_PROBE).any(|byte| *byte == 0);
            blame.lines.push(BlameLine {
                commit,
                text: lossy(text),
            });
            continue;
        }
        let Some(commit) = current else {
            if line.is_empty() {
                continue;
            }
            let id = line.split(|byte| *byte == b' ').next().unwrap_or(line);
            let next = blame.commits.len();
            let index = *known.entry(id.to_vec()).or_insert(next);
            if index == next {
                blame.commits.push(new_commit(id)?);
            }
            current = Some(index);
            continue;
        };
        read_field(&mut blame.commits[commit], line);
    }
    Ok(blame)
}

fn new_commit(id: &[u8]) -> Result<BlameCommit> {
    let id = lossy(id);
    let uncommitted = id.bytes().all(|digit| digit == b'0');
    Ok(BlameCommit {
        id: (!uncommitted).then(|| id.parse()).transpose()?,
        author: Signature {
            name: String::new(),
            email: String::new(),
            time: Timestamp {
                seconds: 0,
                offset_seconds: 0,
            },
        },
        subject: String::new(),
        path: String::new(),
        previous: None,
    })
}

fn read_field(commit: &mut BlameCommit, line: &[u8]) {
    let space = line.iter().position(|byte| *byte == b' ');
    let (key, value) = space.map_or((line, &line[..0]), |at| (&line[..at], &line[at + 1..]));
    match key {
        b"author" => commit.author.name = lossy(value),
        b"author-mail" => {
            let mail = lossy(value);
            commit.author.email = mail.trim_matches(['<', '>']).to_owned();
        }
        b"author-time" => commit.author.time.seconds = lossy(value).parse().unwrap_or_default(),
        b"author-tz" => commit.author.time.offset_seconds = offset_seconds(&lossy(value)),
        b"summary" => commit.subject = lossy(value),
        b"filename" => commit.path = unquote(value),
        b"previous" => {
            let value = lossy(value);
            commit.previous = value
                .split_once(' ')
                .and_then(|(id, path)| Some((id.parse().ok()?, unquote(path.as_bytes()))));
        }
        _ => {}
    }
}

fn unexpected(line: &[u8]) -> Error {
    Error::UnexpectedOutput {
        message: lossy(line),
    }
}
