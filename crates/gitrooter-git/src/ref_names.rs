use crate::{Error, Repository, Result};

pub(crate) const BRANCH_PREFIX: &str = "refs/heads/";
pub(crate) const TAG_PREFIX: &str = "refs/tags/";
pub(crate) const REMOTE_PREFIX: &str = "refs/remotes/";

pub(crate) fn check_revision(name: &str) -> Result<&str> {
    if name.is_empty() || name.starts_with('-') {
        return Err(invalid(name));
    }
    Ok(name)
}

impl Repository {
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
