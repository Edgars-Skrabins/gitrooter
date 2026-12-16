use crate::text::lossy;
use crate::{CommitId, Repository, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub target: CommitId,
    pub is_annotated: bool,
    pub message: Option<String>,
}

impl Repository {
    pub fn tags(&self) -> Result<Vec<Tag>> {
        let repo = self.gix();
        let platform = repo.references()?;
        let mut tags = Vec::new();
        for reference in platform.tags()? {
            let mut reference = reference?;
            let direct = reference.target().try_id().map(ToOwned::to_owned);
            let message = match direct {
                Some(id) => tag_message(&repo, id)?,
                None => None,
            };
            let target = reference.peel_to_id()?.detach();
            tags.push(Tag {
                name: lossy(reference.name().shorten()),
                target: CommitId::from_object_id(target),
                is_annotated: message.is_some(),
                message,
            });
        }
        Ok(tags)
    }
}

fn tag_message(repo: &gix::Repository, id: gix::ObjectId) -> Result<Option<String>> {
    let object = repo.find_object(id)?;
    if object.kind != gix::object::Kind::Tag {
        return Ok(None);
    }
    let tag = object.into_tag();
    let decoded = tag.decode()?;
    Ok(Some(lossy(decoded.message).trim_end().to_owned()))
}
