use crate::text::lossy;
use crate::{CommitId, Error, Repository, Result};

impl Repository {
    pub fn commit(&self, message: &str, amend: bool, sign_off: bool) -> Result<CommitId> {
        let mut args = vec!["commit", "-q", "--cleanup=whitespace", "-F", "-"];
        if amend {
            args.push("--amend");
        }
        if sign_off {
            args.push("--signoff");
        }
        self.write_git_with_input(args, Some(message.as_bytes()))?;
        self.head_id()
    }

    pub fn commit_amend_expecting(
        &self,
        expected: &CommitId,
        message: &str,
        sign_off: bool,
    ) -> Result<CommitId> {
        let actual = self.head_id()?;
        if actual != *expected {
            return Err(Error::HeadMoved {
                expected: expected.clone(),
                actual,
            });
        }
        self.commit(message, true, sign_off)
    }

    pub(crate) fn head_id(&self) -> Result<CommitId> {
        let output = self.write_git(["rev-parse", "--verify", "HEAD"])?;
        lossy(&output).trim().parse()
    }
}
