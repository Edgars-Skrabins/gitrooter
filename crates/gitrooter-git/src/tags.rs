use crate::text::lossy;
use crate::{CommitId, Repository, Result, Timestamp};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub target: CommitId,
    pub is_annotated: bool,
    pub message: Option<String>,
    pub time: Option<Timestamp>,
}

struct Annotation {
    message: String,
    time: Option<Timestamp>,
}

impl Repository {
    pub fn tags(&self) -> Result<Vec<Tag>> {
        let repo = self.gix();
        let platform = repo.references()?;
        let mut tags = Vec::new();
        for mut reference in platform.tags()?.flatten() {
            let direct = reference.target().try_id().map(ToOwned::to_owned);
            let Ok(target) = reference.peel_to_id().map(gix::Id::detach) else {
                continue;
            };
            let annotation = match direct {
                Some(id) => annotation(&repo, id)?,
                None => None,
            };
            let time = match &annotation {
                Some(annotation) => annotation.time.or_else(|| commit_time(&repo, target)),
                None => commit_time(&repo, target),
            };
            tags.push(Tag {
                name: lossy(reference.name().shorten()),
                target: CommitId::from_object_id(target),
                is_annotated: annotation.is_some(),
                message: annotation.map(|annotation| annotation.message),
                time,
            });
        }
        Ok(tags)
    }
}

fn annotation(repo: &gix::Repository, id: gix::ObjectId) -> Result<Option<Annotation>> {
    let object = repo.find_object(id)?;
    if object.kind != gix::object::Kind::Tag {
        return Ok(None);
    }
    let tag = object.into_tag();
    let decoded = tag.decode()?;
    let time = decoded
        .tagger()
        .ok()
        .flatten()
        .map(|tagger| Timestamp::from_signature(&tagger));
    Ok(Some(Annotation {
        message: lossy(decoded.message).trim_end().to_owned(),
        time,
    }))
}

fn commit_time(repo: &gix::Repository, id: gix::ObjectId) -> Option<Timestamp> {
    let commit = repo.find_commit(id).ok()?;
    let committer = commit.committer().ok()?;
    Some(Timestamp::from_signature(&committer))
}
