use gitrooter_git::{Branch, CommitId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartPoint {
    pub label: String,
    pub revision: Option<String>,
    pub remote: bool,
}

impl StartPoint {
    pub fn branch(branch: &Branch) -> StartPoint {
        StartPoint {
            label: branch.name.clone(),
            revision: Some(branch.full_ref.clone()),
            remote: !branch.is_local,
        }
    }

    pub fn commit(id: &CommitId, subject: &str) -> StartPoint {
        StartPoint {
            label: format!("{} {subject}", id.short()).trim_end().to_owned(),
            revision: Some(id.as_str().to_owned()),
            remote: false,
        }
    }
}

pub fn start_points(
    head: &str,
    others: Vec<StartPoint>,
    select_first: bool,
) -> (Vec<StartPoint>, usize) {
    let mut starts = vec![StartPoint {
        label: format!("Current HEAD ({head})"),
        revision: None,
        remote: false,
    }];
    for other in others {
        if !starts.iter().any(|start| start.revision == other.revision) {
            starts.push(other);
        }
    }
    let selected = usize::from(select_first && starts.len() > 1);
    (starts, selected)
}

#[cfg(test)]
mod tests {
    use crate::windows::repository::sync_target::fixtures::{branch, remote_branch};

    use super::*;

    #[test]
    fn offers_head_first_and_drops_duplicates() {
        let feature = StartPoint::branch(&branch("feature", None));
        let remote = StartPoint::branch(&remote_branch("origin/x"));
        let (starts, selected) = start_points(
            "main",
            vec![feature.clone(), feature.clone(), remote.clone()],
            false,
        );
        assert_eq!(selected, 0);
        assert_eq!(starts[0].label, "Current HEAD (main)");
        assert_eq!(starts[0].revision, None);
        assert_eq!(starts[1..], [feature, remote]);
        assert_eq!(starts[1].label, "feature");
        assert_eq!(starts[1].revision.as_deref(), Some("refs/heads/feature"));
        assert_eq!(starts[2].revision.as_deref(), Some("refs/remotes/origin/x"));
        assert!(starts[2].remote);
    }

    #[test]
    fn a_given_start_point_is_selected() {
        let id: CommitId = "1".repeat(40).parse().unwrap();
        let commit = StartPoint::commit(&id, "subject");
        assert!(commit.label.ends_with(" subject"));
        assert_eq!(start_points("main", vec![commit], true).1, 1);
        assert_eq!(start_points("main", Vec::new(), true).1, 0);
    }
}
