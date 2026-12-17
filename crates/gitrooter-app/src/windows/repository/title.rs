use gitrooter_git::{Head, Operation};

pub fn head_label(head: &Head) -> String {
    match head {
        Head::Branch(name) | Head::Unborn(name) => name.clone(),
        Head::Detached(commit) => format!("detached at {}", commit.short()),
    }
}

pub fn window_title(repository: &str, head: Option<&Head>) -> String {
    match head {
        Some(head) => format!("{repository} — {}", head_label(head)),
        None => repository.to_owned(),
    }
}

pub fn operation_label(operation: Operation) -> &'static str {
    match operation {
        Operation::None => "",
        Operation::Merge => "Merge",
        Operation::Rebase => "Rebase",
        Operation::CherryPick => "Cherry-pick",
        Operation::Revert => "Revert",
        Operation::Bisect => "Bisect",
    }
}

#[cfg(test)]
mod tests {
    use gitrooter_git::CommitId;

    use super::*;

    #[test]
    fn titles_show_the_repository_and_its_head() {
        assert_eq!(window_title("gitrooter", None), "gitrooter");
        assert_eq!(
            window_title("gitrooter", Some(&Head::Branch("feat/x".to_owned()))),
            "gitrooter — feat/x"
        );
        assert_eq!(
            window_title("fresh", Some(&Head::Unborn("main".to_owned()))),
            "fresh — main"
        );
        let commit: CommitId = "3f2a91c0123456789abcdef0123456789abcdef0".parse().unwrap();
        assert_eq!(
            window_title("gitrooter", Some(&Head::Detached(commit))),
            "gitrooter — detached at 3f2a91c"
        );
    }

    #[test]
    fn operations_have_labels() {
        assert_eq!(operation_label(Operation::None), "");
        assert_eq!(operation_label(Operation::CherryPick), "Cherry-pick");
    }
}
