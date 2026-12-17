use crate::ref_names::check_revision;
use crate::text::lossy;
use crate::{CommitId, Error, Repository, Result};

impl Repository {
    pub fn resolve_commit(&self, revision: &str) -> Result<CommitId> {
        let invalid = || Error::InvalidRevision {
            revision: revision.to_owned(),
        };
        let name = check_revision(revision).map_err(|_| invalid())?;
        let spec = format!("{name}^{{commit}}");
        let output = self.cli().output(
            &self.command_dir(),
            [
                "rev-parse",
                "--verify",
                "--quiet",
                "--end-of-options",
                &spec,
            ],
        )?;
        if !output.status.success() {
            return Err(invalid());
        }
        lossy(&output.stdout).trim().parse()
    }
}
