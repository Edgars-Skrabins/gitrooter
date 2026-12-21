use crate::ref_names::STASH_REF;
use crate::text::lossy;
use crate::{CommitId, Error, Repository, Result, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
    pub index: usize,
    pub message: String,
    pub id: CommitId,
    pub branch: Option<String>,
    pub time: Timestamp,
}

impl Repository {
    pub fn stashes(&self) -> Result<Vec<Stash>> {
        let repo = self.gix();
        let Some(reference) = repo.try_find_reference(STASH_REF)? else {
            return Ok(Vec::new());
        };
        let mut log = reference.log_iter();
        let Some(lines) = log.all()? else {
            return Ok(Vec::new());
        };
        let mut entries = Vec::new();
        for line in lines {
            let line = line.map_err(|error| Error::UnexpectedOutput {
                message: error.to_string(),
            })?;
            let (branch, message) = split_message(&lossy(line.message));
            entries.push((
                CommitId::from_object_id(line.new_oid()),
                branch,
                message,
                Timestamp::from_signature(&line.signature),
            ));
        }
        Ok(entries
            .into_iter()
            .rev()
            .enumerate()
            .map(|(index, (id, branch, message, time))| Stash {
                index,
                message,
                id,
                branch,
                time,
            })
            .collect())
    }
}

fn split_message(text: &str) -> (Option<String>, String) {
    let rest = text
        .strip_prefix("WIP on ")
        .or_else(|| text.strip_prefix("On "));
    match rest.and_then(|rest| rest.split_once(": ")) {
        Some((branch, message)) => {
            let branch = (branch != "(no branch)").then(|| branch.to_owned());
            (branch, message.to_owned())
        }
        None => (None, text.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_named_stash_messages() {
        assert_eq!(
            split_message("On main: work in progress"),
            (Some("main".to_owned()), "work in progress".to_owned())
        );
    }

    #[test]
    fn splits_default_stash_messages() {
        assert_eq!(
            split_message("WIP on feature/x: abc1234 subject: detail"),
            (
                Some("feature/x".to_owned()),
                "abc1234 subject: detail".to_owned()
            )
        );
    }

    #[test]
    fn handles_detached_and_unknown_messages() {
        assert_eq!(
            split_message("WIP on (no branch): abc1234 subject"),
            (None, "abc1234 subject".to_owned())
        );
        assert_eq!(split_message("custom"), (None, "custom".to_owned()));
    }
}
