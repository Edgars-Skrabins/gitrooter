use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use gitrooter_git::{ConflictBlock, ConflictFile, ConflictPart};
use gitrooter_store::{ConflictChoice, ConflictDraft};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    Ours,
    Theirs,
    Both,
    Edited(String),
}

impl Resolution {
    pub fn title(&self) -> &'static str {
        match self {
            Resolution::Ours => "Resolved with ours",
            Resolution::Theirs => "Resolved with theirs",
            Resolution::Both => "Resolved with both, ours first",
            Resolution::Edited(_) => "Resolved by hand",
        }
    }

    pub fn contents(&self, conflict: &ConflictBlock) -> Vec<u8> {
        match self {
            Resolution::Ours => conflict.ours.clone(),
            Resolution::Theirs => conflict.theirs.clone(),
            Resolution::Both => joined(&conflict.ours, &conflict.theirs),
            Resolution::Edited(text) => with_line_endings(text, conflict),
        }
    }
}

impl From<&Resolution> for ConflictChoice {
    fn from(resolution: &Resolution) -> ConflictChoice {
        match resolution {
            Resolution::Ours => ConflictChoice::Ours,
            Resolution::Theirs => ConflictChoice::Theirs,
            Resolution::Both => ConflictChoice::Both,
            Resolution::Edited(text) => ConflictChoice::Edited(text.clone()),
        }
    }
}

impl From<&ConflictChoice> for Resolution {
    fn from(choice: &ConflictChoice) -> Resolution {
        match choice {
            ConflictChoice::Ours => Resolution::Ours,
            ConflictChoice::Theirs => Resolution::Theirs,
            ConflictChoice::Both => Resolution::Both,
            ConflictChoice::Edited(text) => Resolution::Edited(text.clone()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Draft {
    pub file: Arc<ConflictFile>,
    pub resolutions: Vec<Option<Resolution>>,
    pub editing: BTreeMap<usize, String>,
    pub unfolded: HashSet<usize>,
    pub current: usize,
}

impl Draft {
    pub fn new(file: Arc<ConflictFile>) -> Draft {
        Draft {
            resolutions: vec![None; file.conflicts().count()],
            file,
            editing: BTreeMap::new(),
            unfolded: HashSet::new(),
            current: 0,
        }
    }

    pub fn saved(&self) -> Vec<ConflictDraft> {
        self.file
            .conflicts()
            .enumerate()
            .filter_map(|(index, conflict)| {
                let choice = self.resolutions[index].as_ref().map(ConflictChoice::from);
                let editing = self.editing.get(&index).cloned();
                (choice.is_some() || editing.is_some()).then(|| ConflictDraft {
                    sides: sides_digest(conflict),
                    choice,
                    editing,
                })
            })
            .collect()
    }

    pub fn restored(mut self, saved: &[ConflictDraft]) -> Draft {
        let mut left: Vec<&ConflictDraft> = saved.iter().collect();
        let file = Arc::clone(&self.file);
        for (index, conflict) in file.conflicts().enumerate() {
            if left.is_empty() {
                break;
            }
            let sides = sides_digest(conflict);
            if let Some(position) = left.iter().position(|saved| saved.sides == sides) {
                let saved = left.remove(position);
                self.resolutions[index] = saved.choice.as_ref().map(Resolution::from);
                if let Some(text) = &saved.editing {
                    self.editing.insert(index, text.clone());
                }
            }
        }
        self.current = (0..self.resolutions.len())
            .find(|index| self.is_open(*index))
            .unwrap_or_default();
        self
    }

    pub fn carried_over(&self, file: Arc<ConflictFile>) -> Draft {
        let mut draft = Draft::new(Arc::clone(&file));
        let mut taken = HashSet::new();
        for (position, conflict) in file.conflicts().enumerate() {
            let earlier = self
                .file
                .conflicts()
                .enumerate()
                .find(|(index, old)| !taken.contains(index) && old.has_same_sides(conflict));
            if let Some((index, _)) = earlier {
                taken.insert(index);
                draft.resolutions[position] = self.resolutions[index].clone();
                if let Some(text) = self.editing.get(&index) {
                    draft.editing.insert(position, text.clone());
                }
            }
        }
        if self.file.parts.len() == draft.file.parts.len() {
            draft.unfolded.clone_from(&self.unfolded);
        }
        draft.current = self.current.min(draft.resolutions.len().saturating_sub(1));
        draft
    }

    fn conflict(&self, index: usize) -> Option<&ConflictBlock> {
        self.file.conflicts().nth(index)
    }

    pub fn left(&self) -> usize {
        (0..self.resolutions.len())
            .filter(|index| self.is_open(*index))
            .count()
    }

    pub fn is_open(&self, index: usize) -> bool {
        self.editing.contains_key(&index) || self.resolutions.get(index).is_none_or(Option::is_none)
    }

    pub fn choose(&mut self, index: usize, resolution: Option<Resolution>) {
        if let Some(chosen) = self.resolutions.get_mut(index) {
            *chosen = resolution;
            self.editing.remove(&index);
            self.current = index;
        }
    }

    pub fn choose_rest(&mut self, resolution: &Resolution) {
        for index in 0..self.resolutions.len() {
            if self.resolutions[index].is_none() && !self.editing.contains_key(&index) {
                self.resolutions[index] = Some(resolution.clone());
            }
        }
    }

    pub fn edit(&mut self, index: usize) {
        let Some(conflict) = self.conflict(index) else {
            return;
        };
        let start = self.resolutions[index]
            .as_ref()
            .unwrap_or(&Resolution::Both)
            .contents(conflict);
        let text = String::from_utf8_lossy(&start).replace("\r\n", "\n");
        self.editing.insert(index, text);
        self.current = index;
    }

    pub fn finish_edit(&mut self, index: usize) {
        if let Some(text) = self.editing.remove(&index) {
            self.resolutions[index] = Some(Resolution::Edited(text));
        }
    }

    pub fn can_edit(&self, index: usize) -> bool {
        self.conflict(index).is_some_and(|conflict| {
            [&conflict.ours, &conflict.theirs]
                .into_iter()
                .all(|side| std::str::from_utf8(side).is_ok())
        })
    }

    pub fn replacements(&self) -> Option<Vec<Vec<u8>>> {
        if self.left() > 0 {
            return None;
        }
        self.file
            .conflicts()
            .zip(&self.resolutions)
            .map(|(conflict, resolution)| Some(resolution.as_ref()?.contents(conflict)))
            .collect()
    }

    pub fn side(&self, theirs: bool) -> Vec<u8> {
        self.file
            .parts
            .iter()
            .flat_map(|part| match part {
                ConflictPart::Text(text) => text,
                ConflictPart::Conflict(conflict) if theirs => &conflict.theirs,
                ConflictPart::Conflict(conflict) => &conflict.ours,
            })
            .copied()
            .collect()
    }
}

fn sides_digest(conflict: &ConflictBlock) -> String {
    let mut hasher = Sha256::new();
    for side in [&conflict.ours, &conflict.theirs] {
        let side: Vec<u8> = side.iter().copied().filter(|byte| *byte != b'\r').collect();
        hasher.update(side.len().to_le_bytes());
        hasher.update(side);
    }
    let digest = hasher.finalize();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn joined(first: &[u8], second: &[u8]) -> Vec<u8> {
    let mut joined = first.to_vec();
    if !joined.is_empty() && !joined.ends_with(b"\n") {
        joined.push(b'\n');
    }
    joined.extend_from_slice(second);
    joined
}

fn with_line_endings(text: &str, conflict: &ConflictBlock) -> Vec<u8> {
    let mut text = text.replace("\r\n", "\n");
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    let windows = [&conflict.ours, &conflict.theirs]
        .into_iter()
        .find(|side| !side.is_empty())
        .is_some_and(|side| side.windows(2).any(|pair| pair == b"\r\n"));
    if windows {
        text = text.replace('\n', "\r\n");
    }
    text.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(conflicts: &[(&str, &str)]) -> Arc<ConflictFile> {
        let text: String = conflicts
            .iter()
            .map(|(ours, theirs)| {
                format!("text\n<<<<<<< HEAD\n{ours}=======\n{theirs}>>>>>>> feat\n")
            })
            .collect();
        Arc::new(ConflictFile::parse("a.txt", text.as_bytes()).unwrap())
    }

    #[test]
    fn everything_needs_a_choice_before_saving() {
        let mut draft = Draft::new(file(&[("a\n", "b\n"), ("c\n", "d\n"), ("e\n", "f\n")]));
        draft.choose(0, Some(Resolution::Both));
        assert_eq!((draft.left(), draft.replacements()), (2, None));
        draft.edit(1);
        draft.choose_rest(&Resolution::Theirs);
        assert_eq!((draft.left(), draft.replacements()), (1, None));
        draft.editing.insert(1, "own".to_owned());
        draft.finish_edit(1);
        assert_eq!(
            draft.replacements().unwrap(),
            [b"a\nb\n".to_vec(), b"own\n".to_vec(), b"f\n".to_vec()]
        );
    }

    #[test]
    fn editing_starts_from_the_choice_and_can_be_dropped() {
        let mut draft = Draft::new(file(&[("a\n", "b\n")]));
        draft.edit(0);
        assert_eq!(draft.editing[&0], "a\nb\n");
        draft.choose(0, Some(Resolution::Theirs));
        draft.edit(0);
        assert_eq!(draft.editing[&0], "b\n");
        assert!(draft.is_open(0));
        draft.editing.clear();
        assert_eq!(draft.resolutions[0], Some(Resolution::Theirs));
        assert!(!draft.is_open(0));
    }

    #[test]
    fn choices_follow_conflicts_that_are_still_there() {
        let mut draft = Draft::new(file(&[("a\n", "b\n"), ("c\n", "d\n")]));
        draft.choose(0, Some(Resolution::Ours));
        draft.choose(1, Some(Resolution::Theirs));
        draft.unfolded.insert(2);
        let carried = draft.carried_over(file(&[("new\n", "b\n"), ("c\n", "d\n")]));
        assert_eq!(carried.resolutions, [None, Some(Resolution::Theirs)]);
        assert!(carried.unfolded.contains(&2));
    }

    #[test]
    fn edits_keep_windows_line_endings() {
        let conflict = file(&[("a\r\n", "b\r\n")])
            .conflicts()
            .next()
            .unwrap()
            .clone();
        let edited = Resolution::Edited("one\ntwo".to_owned());
        assert_eq!(edited.contents(&conflict), b"one\r\ntwo\r\n");
        assert_eq!(Resolution::Edited(String::new()).contents(&conflict), b"");
    }
}
