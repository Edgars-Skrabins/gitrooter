use crate::{CommitId, Error, Repository, Result};

pub const BRANCH_PREFIX: &str = "refs/heads/";
pub const TAG_PREFIX: &str = "refs/tags/";
pub const REMOTE_PREFIX: &str = "refs/remotes/";
pub(crate) const STASH_REF: &str = "refs/stash";
const FORBIDDEN_CHARACTERS: &[char] = &['~', '^', ':', '?', '*', '[', '\\'];
const LOCK_SUFFIX: &str = ".lock";
const COMMIT_ID_LENGTHS: &[usize] = &[40, 64];
const RESERVED_NAMES: &[&str] = &[
    "HEAD",
    "FETCH_HEAD",
    "ORIG_HEAD",
    "MERGE_HEAD",
    "REBASE_HEAD",
    "REVERT_HEAD",
    "CHERRY_PICK_HEAD",
    "BISECT_HEAD",
    "AUTO_MERGE",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RefNameProblem {
    #[error("enter a name")]
    Empty,
    #[error("names cannot start with \"-\"")]
    LeadingDash,
    #[error("Git reserves this name")]
    Reserved,
    #[error("names cannot look like a commit id")]
    CommitId,
    #[error("names cannot contain spaces or control characters")]
    Whitespace,
    #[error("names cannot contain {0:?}")]
    Character(char),
    #[error("names cannot contain \"..\"")]
    DoubleDot,
    #[error("names cannot contain \"@{{\"")]
    AtBrace,
    #[error("\"@\" alone is not a valid name")]
    At,
    #[error("names cannot start or end with \"/\" or contain \"//\"")]
    Slash,
    #[error("parts of a name cannot start with \".\"")]
    LeadingDot,
    #[error("parts of a name cannot end with \".lock\"")]
    LockSuffix,
    #[error("names cannot end with \".\"")]
    TrailingDot,
}

pub fn branch_name_problem(name: &str) -> Option<RefNameProblem> {
    if name.is_empty() {
        return Some(RefNameProblem::Empty);
    }
    if name.starts_with('-') {
        return Some(RefNameProblem::LeadingDash);
    }
    if RESERVED_NAMES.contains(&name) {
        return Some(RefNameProblem::Reserved);
    }
    if COMMIT_ID_LENGTHS.contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Some(RefNameProblem::CommitId);
    }
    if name.chars().any(|c| c == ' ' || c.is_ascii_control()) {
        return Some(RefNameProblem::Whitespace);
    }
    if let Some(c) = name.chars().find(|c| FORBIDDEN_CHARACTERS.contains(c)) {
        return Some(RefNameProblem::Character(c));
    }
    if name.contains("..") {
        return Some(RefNameProblem::DoubleDot);
    }
    if name.contains("@{") {
        return Some(RefNameProblem::AtBrace);
    }
    if name == "@" {
        return Some(RefNameProblem::At);
    }
    if name.starts_with('/') || name.ends_with('/') || name.contains("//") {
        return Some(RefNameProblem::Slash);
    }
    if name.split('/').any(|part| part.starts_with('.')) {
        return Some(RefNameProblem::LeadingDot);
    }
    if name.split('/').any(|part| part.ends_with(LOCK_SUFFIX)) {
        return Some(RefNameProblem::LockSuffix);
    }
    if name.ends_with('.') {
        return Some(RefNameProblem::TrailingDot);
    }
    None
}

pub fn short_ref_name(full_ref: &str) -> &str {
    [BRANCH_PREFIX, REMOTE_PREFIX, TAG_PREFIX]
        .into_iter()
        .find_map(|prefix| full_ref.strip_prefix(prefix))
        .unwrap_or(full_ref)
}

pub(crate) fn check_revision(name: &str) -> Result<&str> {
    if name.is_empty() || name.starts_with('-') {
        return Err(invalid(name));
    }
    Ok(name)
}

impl Repository {
    pub fn ref_target(&self, full_ref: &str) -> Result<Option<CommitId>> {
        let repo = self.gix();
        let Some(mut reference) = repo.try_find_reference(full_ref)? else {
            return Ok(None);
        };
        let target = reference.peel_to_id()?.detach();
        Ok(Some(CommitId::from_object_id(target)))
    }

    pub fn expect_ref(&self, full_ref: &str, expected: Option<&CommitId>) -> Result<()> {
        let actual = self.ref_target(full_ref)?;
        if actual.as_ref() == expected {
            return Ok(());
        }
        Err(Error::RefMoved {
            name: short_ref_name(full_ref).to_owned(),
            expected: expected.cloned(),
            actual,
        })
    }

    pub(crate) fn check_new_branch_name<'a>(&self, name: &'a str) -> Result<&'a str> {
        if branch_name_problem(name).is_some() {
            return Err(invalid(name));
        }
        self.check_ref_name(BRANCH_PREFIX, name)
    }

    pub(crate) fn check_ref_name<'a>(&self, prefix: &str, name: &'a str) -> Result<&'a str> {
        check_revision(name)?;
        let full = format!("{prefix}{name}");
        let output = self
            .cli()
            .output(&self.command_dir(), ["check-ref-format", full.as_str()])?;
        if output.status.success() {
            Ok(name)
        } else {
            Err(invalid(name))
        }
    }
}

fn invalid(name: &str) -> Error {
    Error::InvalidRefName {
        name: name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_why_branch_names_are_invalid() {
        let cases = [
            ("", RefNameProblem::Empty),
            ("-x", RefNameProblem::LeadingDash),
            ("HEAD", RefNameProblem::Reserved),
            ("ORIG_HEAD", RefNameProblem::Reserved),
            (
                "0123456789abcdef0123456789abcdef01234567",
                RefNameProblem::CommitId,
            ),
            ("a b", RefNameProblem::Whitespace),
            ("a\tb", RefNameProblem::Whitespace),
            ("a~1", RefNameProblem::Character('~')),
            ("a\\b", RefNameProblem::Character('\\')),
            ("a..b", RefNameProblem::DoubleDot),
            ("a@{1}", RefNameProblem::AtBrace),
            ("@", RefNameProblem::At),
            ("a/", RefNameProblem::Slash),
            ("a//b", RefNameProblem::Slash),
            ("a/.b", RefNameProblem::LeadingDot),
            ("a.lock/b", RefNameProblem::LockSuffix),
            ("a.", RefNameProblem::TrailingDot),
        ];
        for (name, problem) in cases {
            assert_eq!(branch_name_problem(name), Some(problem), "{name}");
        }
        for name in ["main", "feature/x", "a.b", "v1.0", "a@b", "x-y_z"] {
            assert_eq!(branch_name_problem(name), None, "{name}");
        }
        assert_eq!(
            RefNameProblem::Character('~').to_string(),
            "names cannot contain '~'"
        );
    }

    #[test]
    fn short_names_drop_the_ref_prefix() {
        assert_eq!(short_ref_name("refs/heads/feat/x"), "feat/x");
        assert_eq!(short_ref_name("refs/remotes/origin/x"), "origin/x");
        assert_eq!(short_ref_name("refs/tags/v1"), "v1");
        assert_eq!(short_ref_name("HEAD"), "HEAD");
    }

    #[test]
    fn rejects_empty_and_option_like_revisions() {
        for name in ["", "-D", "--abort", "-"] {
            assert!(
                matches!(check_revision(name), Err(Error::InvalidRefName { .. })),
                "{name}"
            );
        }
        for name in ["main", "HEAD~1", "origin/feature", "v1.0", "a-b"] {
            assert_eq!(check_revision(name).unwrap(), name);
        }
    }
}
