#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HunkRef {
    pub file: usize,
    pub hunk: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LineRef {
    pub file: usize,
    pub hunk: usize,
    pub line: usize,
}

impl LineRef {
    pub fn hunk_ref(&self) -> HunkRef {
        HunkRef {
            file: self.file,
            hunk: self.hunk,
        }
    }
}
