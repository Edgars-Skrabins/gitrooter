use std::fmt;
use std::str::FromStr;

use crate::{Error, Result};

const SHORT_LENGTH: usize = 7;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommitId(String);

impl CommitId {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn short(&self) -> &str {
        &self.0[..SHORT_LENGTH.min(self.0.len())]
    }

    pub(crate) fn from_object_id(id: gix::ObjectId) -> CommitId {
        CommitId(id.to_string())
    }

    pub(crate) fn to_object_id(&self) -> Result<gix::ObjectId> {
        gix::ObjectId::from_hex(self.0.as_bytes()).map_err(|_| Error::InvalidRevision {
            revision: self.0.clone(),
        })
    }
}

impl FromStr for CommitId {
    type Err = Error;

    fn from_str(text: &str) -> Result<CommitId> {
        let is_full_length = text.len() == 40 || text.len() == 64;
        if is_full_length && text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            Ok(CommitId(text.to_ascii_lowercase()))
        } else {
            Err(Error::InvalidRevision {
                revision: text.to_owned(),
            })
        }
    }
}

impl fmt::Display for CommitId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_hex_ids() {
        let id: CommitId = "0123456789ABCDEF0123456789abcdef01234567".parse().unwrap();
        assert_eq!(id.as_str(), "0123456789abcdef0123456789abcdef01234567");
        assert_eq!(id.short(), "0123456");
    }

    #[test]
    fn rejects_partial_or_invalid_ids() {
        assert!("0123456".parse::<CommitId>().is_err());
        assert!(
            "z123456789abcdef0123456789abcdef01234567"
                .parse::<CommitId>()
                .is_err()
        );
    }

    #[test]
    fn converts_to_object_ids() {
        let id: CommitId = "0123456789abcdef0123456789abcdef01234567".parse().unwrap();
        assert_eq!(id.to_object_id().unwrap().to_string(), id.as_str());
    }
}
