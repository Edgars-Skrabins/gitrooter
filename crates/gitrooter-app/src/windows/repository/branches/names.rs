use gitrooter_git::{Branch, RefNameProblem, branch_name_problem};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NameFeedback {
    pub valid: bool,
    pub error: String,
}

impl NameFeedback {
    fn rejected(error: &str) -> NameFeedback {
        let mut characters = error.chars();
        let error = characters.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(characters).collect::<String>() + "."
        });
        NameFeedback {
            valid: false,
            error,
        }
    }
}

pub fn name_feedback(name: &str, branches: &[Branch], original: Option<&str>) -> NameFeedback {
    match branch_name_problem(name) {
        Some(RefNameProblem::Empty) => return NameFeedback::default(),
        Some(problem) => return NameFeedback::rejected(&problem.to_string()),
        None => {}
    }
    if original == Some(name) {
        return NameFeedback::default();
    }
    for branch in branches.iter().filter(|branch| branch.is_local) {
        if Some(branch.name.as_str()) == original {
            continue;
        }
        if branch.name == name {
            return NameFeedback::rejected(&format!("a branch named {name} already exists"));
        }
        if is_inside(name, &branch.name) || is_inside(&branch.name, name) {
            return NameFeedback::rejected(&format!(
                "this name conflicts with the branch {}",
                branch.name
            ));
        }
    }
    NameFeedback {
        valid: true,
        error: String::new(),
    }
}

fn is_inside(name: &str, folder: &str) -> bool {
    name.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use crate::windows::repository::sync_target::fixtures::{branch, remote_branch};

    use super::*;

    #[test]
    fn empty_names_are_invalid_without_an_error() {
        assert_eq!(name_feedback("", &[], None), NameFeedback::default());
    }

    #[test]
    fn explains_invalid_and_taken_names() {
        let branches = [
            branch("main", None),
            branch("feat/x", None),
            remote_branch("origin/free"),
        ];
        let error = |name: &str| name_feedback(name, &branches, None).error;
        assert_eq!(
            error("a b"),
            "Names cannot contain spaces or control characters."
        );
        assert_eq!(error("@"), "\"@\" alone is not a valid name.");
        assert_eq!(error("HEAD"), "Git reserves this name.");
        assert_eq!(error("main"), "A branch named main already exists.");
        assert_eq!(error("feat"), "This name conflicts with the branch feat/x.");
        assert_eq!(error("main/x"), "This name conflicts with the branch main.");
        assert!(name_feedback("feat/y", &branches, None).valid);
        assert!(name_feedback("mainline", &branches, None).valid);
    }

    #[test]
    fn renaming_needs_a_different_name_but_ignores_the_branch_itself() {
        let branches = [branch("main", None), branch("feat", None)];
        assert_eq!(
            name_feedback("feat", &branches, Some("feat")),
            NameFeedback::default()
        );
        assert!(name_feedback("feat/x", &branches, Some("feat")).valid);
        assert!(!name_feedback("main", &branches, Some("feat")).valid);
    }
}
