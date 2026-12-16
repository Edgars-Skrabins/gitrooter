use crate::text::lossy;
use crate::{CommitId, Repository, Result};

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

    pub(crate) fn head_id(&self) -> Result<CommitId> {
        let output = self.write_git(["rev-parse", "--verify", "HEAD"])?;
        lossy(&output).trim().parse()
    }
}
