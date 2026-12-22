use std::cell::OnceCell;
use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::BuildHasher;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::diff::MAX_FILE_BYTES;
use crate::text::lossy;
use crate::{Error, Repository, Result};

const MARKER_LENGTH: usize = 7;
const STAGES: [&str; 3] = ["2", "1", "3"];
const MERGE_FOLDER: &str = "gitrooter-merge-";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictBlock {
    pub ours: Vec<u8>,
    pub original: Option<Vec<u8>>,
    pub theirs: Vec<u8>,
    source: Vec<u8>,
}

impl ConflictBlock {
    pub fn has_same_sides(&self, other: &ConflictBlock) -> bool {
        same_text(&self.ours, &other.ours) && same_text(&self.theirs, &other.theirs)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictPart {
    Text(Vec<u8>),
    Conflict(ConflictBlock),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictFile {
    pub path: String,
    pub parts: Vec<ConflictPart>,
    pub ours_name: String,
    pub theirs_name: String,
}

impl ConflictFile {
    pub fn parse(path: &str, contents: &[u8]) -> Option<ConflictFile> {
        ConflictFile::parse_with(path, contents, |_| None)
    }

    fn parse_with(
        path: &str,
        contents: &[u8],
        choose: impl Fn(Vec<Sides>) -> Option<Sides>,
    ) -> Option<ConflictFile> {
        let mut file = ConflictFile {
            path: path.to_owned(),
            parts: Vec::new(),
            ours_name: String::new(),
            theirs_name: String::new(),
        };
        let lines: Vec<&[u8]> = contents.split_inclusive(|byte| *byte == b'\n').collect();
        let mut text = Vec::new();
        let mut position = 0;
        while position < lines.len() {
            match read_conflict(&lines[position..]) {
                Some(found) => {
                    let mut sides = found.sides;
                    let sides = if sides.len() == 1 {
                        sides.pop()?
                    } else {
                        choose(sides)?
                    };
                    if !text.is_empty() {
                        file.parts
                            .push(ConflictPart::Text(std::mem::take(&mut text)));
                    }
                    if file.conflicts().next().is_none() {
                        file.ours_name = found.ours_name;
                        file.theirs_name = found.theirs_name;
                    }
                    file.parts.push(ConflictPart::Conflict(ConflictBlock {
                        ours: sides.ours,
                        original: sides.original,
                        theirs: sides.theirs,
                        source: lines[position..position + found.length].concat(),
                    }));
                    position += found.length;
                }
                None => {
                    text.extend_from_slice(lines[position]);
                    position += 1;
                }
            }
        }
        if !text.is_empty() {
            file.parts.push(ConflictPart::Text(text));
        }
        let has_conflicts = file.conflicts().next().is_some();
        has_conflicts.then_some(file)
    }

    pub fn conflicts(&self) -> impl Iterator<Item = &ConflictBlock> {
        self.parts.iter().filter_map(|part| match part {
            ConflictPart::Conflict(conflict) => Some(conflict),
            ConflictPart::Text(_) => None,
        })
    }

    pub fn contents(&self) -> Vec<u8> {
        self.parts
            .iter()
            .flat_map(|part| match part {
                ConflictPart::Text(text) => text,
                ConflictPart::Conflict(conflict) => &conflict.source,
            })
            .copied()
            .collect()
    }

    fn has_other_markers(&self) -> bool {
        self.parts.iter().any(|part| match part {
            ConflictPart::Text(text) => text
                .split(|byte| *byte == b'\n')
                .any(|line| marker(line, b'<').is_some() || marker(line, b'>').is_some()),
            ConflictPart::Conflict(_) => false,
        })
    }

    fn resolved(&self, replacements: &[Vec<u8>]) -> Vec<u8> {
        let mut replacements = replacements.iter();
        self.parts
            .iter()
            .flat_map(|part| match part {
                ConflictPart::Text(text) => text.as_slice(),
                ConflictPart::Conflict(conflict) => replacements
                    .next()
                    .map_or(conflict.source.as_slice(), Vec::as_slice),
            })
            .copied()
            .collect()
    }

    fn add_originals(&mut self, merged: &ConflictFile) {
        for part in &mut self.parts {
            if let ConflictPart::Conflict(conflict) = part
                && conflict.original.is_none()
            {
                conflict.original = merged
                    .conflicts()
                    .find(|candidate| candidate.has_same_sides(conflict))
                    .and_then(|candidate| candidate.original.clone());
            }
        }
    }
}

struct Sides {
    ours: Vec<u8>,
    original: Option<Vec<u8>>,
    theirs: Vec<u8>,
}

struct FoundConflict {
    sides: Vec<Sides>,
    length: usize,
    ours_name: String,
    theirs_name: String,
}

fn read_conflict(lines: &[&[u8]]) -> Option<FoundConflict> {
    let ours_name = marker(lines.first()?, b'<')?;
    for (index, line) in lines.iter().enumerate().skip(1) {
        if let Some(theirs_name) = marker(line, b'>') {
            let sides = possible_sides(&lines[1..index]);
            return (!sides.is_empty()).then_some(FoundConflict {
                sides,
                length: index + 1,
                ours_name,
                theirs_name,
            });
        }
        if marker(line, b'<').is_some() {
            return None;
        }
    }
    None
}

fn possible_sides(lines: &[&[u8]]) -> Vec<Sides> {
    let is_divider = |line: &[u8]| marker(line, b'=').is_some_and(|name| name.is_empty());
    let dividers = (0..lines.len()).filter(|index| is_divider(lines[*index]));
    dividers
        .map(|divider| {
            let before = &lines[..divider];
            let original = before.iter().position(|line| marker(line, b'|').is_some());
            Sides {
                ours: before[..original.unwrap_or(divider)].concat(),
                original: original.map(|start| before[start + 1..].concat()),
                theirs: lines[divider + 1..].concat(),
            }
        })
        .collect()
}

fn marker(line: &[u8], symbol: u8) -> Option<String> {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let (marker, name) = line.split_at_checked(MARKER_LENGTH)?;
    let is_marker =
        marker.iter().all(|byte| *byte == symbol) && (name.is_empty() || name.starts_with(b" "));
    is_marker.then(|| lossy(name).trim().to_owned())
}

fn has_lines(version: &[u8], part: &[u8]) -> bool {
    let version = plain_lines(version);
    let part = plain_lines(part);
    part.is_empty() || version.windows(part.len()).any(|lines| lines == part)
}

fn plain_lines(text: &[u8]) -> Vec<&[u8]> {
    text.split_inclusive(|byte| *byte == b'\n')
        .map(|line| {
            let line = line.strip_suffix(b"\n").unwrap_or(line);
            line.strip_suffix(b"\r").unwrap_or(line)
        })
        .collect()
}

fn same_text(left: &[u8], right: &[u8]) -> bool {
    let visible =
        |text: &[u8]| -> Vec<u8> { text.iter().copied().filter(|byte| *byte != b'\r').collect() };
    visible(left) == visible(right)
}

struct MergeFolder(PathBuf);

impl MergeFolder {
    fn create(parent: &Path) -> Result<MergeFolder> {
        let name = format!("{MERGE_FOLDER}{:016x}", RandomState::new().hash_one(0u8));
        let path = parent.join(name);
        fs::create_dir(&path)?;
        Ok(MergeFolder(path))
    }
}

impl Drop for MergeFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Repository {
    pub fn conflict_file(&self, path: &str) -> Result<Option<ConflictFile>> {
        let Some(contents) = self.conflicted_contents(path)? else {
            return Ok(None);
        };
        let Some(mut file) = self.parse_conflicts(path, &contents) else {
            return Ok(None);
        };
        if file.conflicts().any(|conflict| conflict.original.is_none()) {
            match self.merge_with_originals(path) {
                Ok(Some(merged)) => file.add_originals(&merged),
                Ok(None) => {}
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(_) => {}
            }
        }
        Ok(Some(file))
    }

    pub fn resolve_conflicts(&self, file: &ConflictFile, replacements: &[Vec<u8>]) -> Result<()> {
        let current = self.conflicted_contents(&file.path)?;
        let complete = replacements.len() == file.conflicts().count();
        if !complete || current != Some(file.contents()) {
            return Err(Error::DiffChanged {
                path: file.path.clone(),
            });
        }
        fs::write(
            self.work_dir()?.join(&file.path),
            file.resolved(replacements),
        )?;
        self.mark_resolved(&file.path)
    }

    fn conflicted_contents(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let full_path = self.work_dir()?.join(path);
        let metadata = match fs::symlink_metadata(&full_path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES as u64 {
            return Ok(None);
        }
        let contents = fs::read(&full_path)?;
        Ok((!contents.contains(&0)).then_some(contents))
    }

    fn parse_conflicts(&self, path: &str, contents: &[u8]) -> Option<ConflictFile> {
        let stored = OnceCell::new();
        let file = ConflictFile::parse_with(path, contents, |sides| {
            let [ours, original, theirs] = stored.get_or_init(|| {
                STAGES.map(|stage| self.stored_version(path, stage).unwrap_or_default())
            });
            let mut fitting = sides.into_iter().filter(|sides| {
                has_lines(ours, &sides.ours)
                    && has_lines(original, sides.original.as_deref().unwrap_or_default())
                    && has_lines(theirs, &sides.theirs)
            });
            let sides = fitting.next()?;
            fitting.next().is_none().then_some(sides)
        })?;
        (!file.has_other_markers()).then_some(file)
    }

    fn stored_version(&self, path: &str, stage: &str) -> Result<Vec<u8>> {
        self.cli().run(
            &self.work_dir()?,
            ["cat-file", "blob", &format!(":{stage}:{path}")],
        )
    }

    fn merge_with_originals(&self, path: &str) -> Result<Option<ConflictFile>> {
        let dir = self.work_dir()?;
        let folder = MergeFolder::create(self.gix().git_dir())?;
        let mut args = vec![
            "merge-file".to_owned(),
            "-p".to_owned(),
            "--diff3".to_owned(),
        ];
        for stage in STAGES {
            let contents = self.stored_version(path, stage)?;
            let file = folder.0.join(stage);
            fs::write(&file, contents)?;
            args.push(file.display().to_string());
        }
        let output = self.cli().output(&dir, &args)?;
        Ok(self.parse_conflicts(path, &output.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only(contents: &str) -> ConflictBlock {
        let file = ConflictFile::parse("a", contents.as_bytes()).unwrap();
        assert_eq!(file.contents(), contents.as_bytes());
        file.conflicts().next().unwrap().clone()
    }

    #[test]
    fn conflicts_are_split_from_the_text_around_them() {
        let contents = "one\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> refs/heads/feat\ntwo\n<<<<<<< HEAD\n=======\nadded\n>>>>>>> refs/heads/feat";
        let file = ConflictFile::parse("a", contents.as_bytes()).unwrap();
        assert_eq!(file.contents(), contents.as_bytes());
        assert_eq!(
            (file.ours_name.as_str(), file.theirs_name.as_str()),
            ("HEAD", "refs/heads/feat")
        );
        assert_eq!(file.parts.len(), 4);
        let result = file.resolved(&[b"ours\ntheirs\n".to_vec(), Vec::new()]);
        assert_eq!(result, b"one\nours\ntheirs\ntwo\n");
    }

    #[test]
    fn original_lines_and_windows_line_endings_are_understood() {
        let conflict =
            only("<<<<<<< a\r\nours\r\n||||||| base\r\nold\r\n=======\r\ntheirs\r\n>>>>>>> b\r\n");
        assert_eq!(conflict.ours, b"ours\r\n");
        assert_eq!(conflict.original.as_deref(), Some(b"old\r\n".as_slice()));
        assert_eq!(conflict.theirs, b"theirs\r\n");
    }

    #[test]
    fn nested_conflicts_stay_part_of_the_original() {
        let conflict = only(
            "<<<<<<< a\nours\n||||||| base\n<<<<<<<<< x\n1\n=========\n2\n>>>>>>>>> y\n=======\ntheirs\n>>>>>>> b\n",
        );
        assert_eq!(conflict.ours, b"ours\n");
        assert_eq!(conflict.theirs, b"theirs\n");
    }

    #[test]
    fn text_that_only_looks_like_a_conflict_is_left_alone() {
        for contents in [
            "",
            "title\n=======\ntext\n",
            "<<<<<<< a\nours\n",
            "<<<<<<< a\nours\n>>>>>>> b\n",
            "<<<<<<<a\n=======\n>>>>>>>b\n",
        ] {
            assert_eq!(
                ConflictFile::parse("a", contents.as_bytes()),
                None,
                "{contents}"
            );
        }
        let file = ConflictFile::parse(
            "a",
            b"<<<<<<< broken\n<<<<<<< a\nours\n=======\ntheirs\n>>>>>>> b\n",
        )
        .unwrap();
        assert_eq!(
            file.parts[0],
            ConflictPart::Text(b"<<<<<<< broken\n".to_vec())
        );
        assert_eq!(file.ours_name, "a");
    }
}
