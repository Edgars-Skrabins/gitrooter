use chrono::{DateTime, Utc};
use gitrooter_github::{
    Check, CheckState, Comment, MergeStatus, PullRequest, PullRequestCommit, PullRequestDetails,
    PullRequestState, ReviewDecision, ReviewState, Reviewer,
};
use slint::{ModelRc, SharedString, VecModel};

use crate::initials::initials;
use crate::markdown::{is_web_address, markdown_blocks};
use crate::model_index::count;
use crate::relative_time::{relative_time, relative_time_short};
use crate::windows::repository::pull_requests::related::{Related, Relation};
use crate::{
    CheckItem, CommentItem, FileCommitItem, PullRequestHeader, PullRequestItem,
    RelatedPullRequestItem, ReviewerItem, Tone,
};

const SHORT_ID: usize = 7;
const SHARED_NAMES: usize = 8;

pub fn state_label(pull_request: &PullRequest) -> &'static str {
    match pull_request.state {
        PullRequestState::Open if pull_request.is_draft => "Draft",
        PullRequestState::Open => "Open",
        PullRequestState::Merged => "Merged",
        PullRequestState::Closed => "Closed",
    }
}

pub fn state_tone(pull_request: &PullRequest) -> Tone {
    match pull_request.state {
        PullRequestState::Open if pull_request.is_draft => Tone::Neutral,
        PullRequestState::Open => Tone::Success,
        PullRequestState::Merged => Tone::Accent,
        PullRequestState::Closed => Tone::Danger,
    }
}

pub fn matches(pull_request: &PullRequest, filter: &str) -> bool {
    let number = format!("#{}", pull_request.number);
    [
        number.as_str(),
        &pull_request.title,
        &pull_request.author,
        &pull_request.head_branch,
        &pull_request.base_branch,
    ]
    .iter()
    .any(|text| text.to_lowercase().contains(filter))
}

fn head_name(pull_request: &PullRequest) -> String {
    match &pull_request.head_owner {
        Some(owner) if pull_request.is_from_fork => format!("{owner}:{}", pull_request.head_branch),
        None => format!("deleted fork:{}", pull_request.head_branch),
        _ => pull_request.head_branch.clone(),
    }
}

fn check_look(state: CheckState) -> (&'static str, Tone) {
    match state {
        CheckState::Failed => ("Failed", Tone::Danger),
        CheckState::Running => ("Running", Tone::Warning),
        CheckState::Passed => ("Passed", Tone::Success),
        CheckState::Skipped => ("Skipped", Tone::Neutral),
    }
}

fn review_look(state: ReviewState) -> (&'static str, Tone) {
    match state {
        ReviewState::Requested => ("Waiting for review", Tone::Warning),
        ReviewState::Approved => ("Approved", Tone::Success),
        ReviewState::ChangesRequested => ("Changes requested", Tone::Danger),
        ReviewState::Commented => ("Commented", Tone::Neutral),
        ReviewState::Dismissed => ("Dismissed", Tone::Neutral),
    }
}

pub fn request_item(pull_request: &PullRequest, worktree: &str, now: i64) -> PullRequestItem {
    let open = pull_request.state == PullRequestState::Open;
    let (review, review_tone) = match pull_request.review_decision.filter(|_| open) {
        Some(ReviewDecision::Approved) => ("Approved", Tone::Success),
        Some(ReviewDecision::ChangesRequested) => ("Changes", Tone::Danger),
        Some(ReviewDecision::ReviewRequired) | None => ("", Tone::Neutral),
    };
    let (checks, checks_tone) = match pull_request.checks.filter(|_| open) {
        Some(CheckState::Failed) => ("Checks failed", Tone::Danger),
        Some(CheckState::Running) => ("Checks running", Tone::Warning),
        Some(CheckState::Passed) => ("Checks passed", Tone::Success),
        Some(CheckState::Skipped) | None => ("", Tone::Neutral),
    };
    let updated = pull_request.updated_at.timestamp();
    PullRequestItem {
        number: number_view(pull_request.number),
        title: pull_request.title.as_str().into(),
        author: pull_request.author.as_str().into(),
        updated: relative_time_short(now, updated).into(),
        state: state_label(pull_request).into(),
        state_tone: state_tone(pull_request),
        review: review.into(),
        review_tone,
        checks: checks.into(),
        checks_tone,
        worktree: worktree.into(),
        tooltip: format!(
            "{}\n{} → {}\nUpdated {}",
            pull_request.title,
            head_name(pull_request),
            pull_request.base_branch,
            relative_time(now, updated)
        )
        .into(),
    }
}

pub fn header(pull_request: &PullRequest, commits: usize, now: i64) -> PullRequestHeader {
    let labels: Vec<SharedString> = pull_request.labels.iter().map(Into::into).collect();
    PullRequestHeader {
        number: number_view(pull_request.number),
        title: pull_request.title.as_str().into(),
        author: pull_request.author.as_str().into(),
        updated: format!(
            "opened {}, updated {}",
            relative_time(now, pull_request.created_at.timestamp()),
            relative_time(now, pull_request.updated_at.timestamp())
        )
        .into(),
        head: head_name(pull_request).into(),
        base: pull_request.base_branch.as_str().into(),
        state: state_label(pull_request).into(),
        state_tone: state_tone(pull_request),
        additions: count(pull_request.additions),
        deletions: count(pull_request.deletions),
        files: count(pull_request.changed_files),
        commits: count(commits),
        url: pull_request.url.as_str().into(),
        labels: ModelRc::new(VecModel::from(labels)),
    }
}

pub fn merge_look(details: &PullRequestDetails) -> (&'static str, String, Tone) {
    match details.summary.state {
        PullRequestState::Merged => {
            let by = details
                .merged_by
                .as_ref()
                .map(|name| format!("by {name}"))
                .unwrap_or_default();
            return ("Merged", by, Tone::Accent);
        }
        PullRequestState::Closed => {
            return ("Closed", "without being merged".to_owned(), Tone::Danger);
        }
        PullRequestState::Open => {}
    }
    let status = if details.summary.is_draft && details.merge_status != MergeStatus::Conflicts {
        MergeStatus::Draft
    } else {
        details.merge_status
    };
    let (title, detail, tone) = match status {
        MergeStatus::Ready => ("Ready to merge", "", Tone::Success),
        MergeStatus::Conflicts => (
            "Conflicts",
            "with the target branch have to be resolved first",
            Tone::Danger,
        ),
        MergeStatus::Behind => (
            "Behind",
            "the target branch and has to be updated first",
            Tone::Warning,
        ),
        MergeStatus::Blocked => (
            "Cannot merge yet",
            "a required review or check is missing",
            Tone::Warning,
        ),
        MergeStatus::ChecksNotPassed => {
            ("Can merge", "but not all checks have passed", Tone::Warning)
        }
        MergeStatus::Draft => ("Draft", "not ready for review yet", Tone::Neutral),
        MergeStatus::Unknown => (
            "Not known yet",
            "GitHub is still working out whether this can merge",
            Tone::Neutral,
        ),
    };
    (title, detail.to_owned(), tone)
}

pub fn reviewer_item(reviewer: &Reviewer) -> ReviewerItem {
    let (state, tone) = review_look(reviewer.state);
    ReviewerItem {
        name: if reviewer.is_team {
            format!("{} (team)", reviewer.name).into()
        } else {
            reviewer.name.as_str().into()
        },
        initials: initials(&reviewer.name, "").into(),
        state: state.into(),
        tone,
    }
}

pub fn check_item(check: &Check) -> CheckItem {
    let (state, tone) = check_look(check.state);
    CheckItem {
        name: check.name.as_str().into(),
        description: check.description.as_str().into(),
        state: state.into(),
        tone,
        url: check
            .url
            .as_deref()
            .filter(|url| is_web_address(url))
            .unwrap_or_default()
            .into(),
    }
}

pub fn checks_summary(details: &PullRequestDetails) -> String {
    let parts: Vec<String> = [
        CheckState::Failed,
        CheckState::Running,
        CheckState::Passed,
        CheckState::Skipped,
    ]
    .into_iter()
    .filter_map(|state| {
        let found = details
            .checks
            .iter()
            .filter(|check| check.state == state)
            .count();
        let label = check_look(state).0.to_lowercase();
        (found > 0).then(|| format!("{found} {label}"))
    })
    .collect();
    if parts.is_empty() {
        return "None".to_owned();
    }
    let summary = parts.join(", ");
    if details.total_checks > details.checks.len() {
        format!(
            "{summary}, first {} of {}",
            details.checks.len(),
            details.total_checks
        )
    } else {
        summary
    }
}

pub fn related_item(related: &Related<'_>, worktree: &str) -> RelatedPullRequestItem {
    let pull_request = related.pull_request;
    let (relation, tooltip) = match &related.relation {
        Relation::BuildsOn => ("Builds on".to_owned(), String::new()),
        Relation::BuiltOnBy => ("Next in the stack".to_owned(), String::new()),
        Relation::SameBranch => ("Same branch".to_owned(), String::new()),
        Relation::SameFiles(paths) => {
            let mut names: Vec<&str> = paths
                .iter()
                .take(SHARED_NAMES)
                .map(String::as_str)
                .collect();
            let more = format!("and {} more", paths.len().saturating_sub(SHARED_NAMES));
            if paths.len() > SHARED_NAMES {
                names.push(&more);
            }
            let files = if paths.len() == 1 { "file" } else { "files" };
            (format!("{} shared {files}", paths.len()), names.join("\n"))
        }
    };
    RelatedPullRequestItem {
        number: number_view(pull_request.number),
        title: pull_request.title.as_str().into(),
        state: state_label(pull_request).into(),
        state_tone: state_tone(pull_request),
        relation: relation.into(),
        worktree: worktree.into(),
        tooltip: related_tooltip(pull_request, worktree, &tooltip).into(),
    }
}

fn related_tooltip(pull_request: &PullRequest, worktree: &str, files: &str) -> String {
    let mut lines = vec![pull_request.title.clone()];
    if !worktree.is_empty() {
        lines.push(format!("Checked out in {worktree}"));
    }
    if !files.is_empty() {
        lines.push(files.to_owned());
    }
    lines.join("\n")
}

pub fn comment_item(comment: &Comment, now: i64) -> CommentItem {
    let (review, review_tone) = comment.review.map_or(("", Tone::Neutral), review_look);
    CommentItem {
        author: comment.author.as_str().into(),
        initials: initials(&comment.author, "").into(),
        when: relative_time(now, comment.created_at.timestamp()).into(),
        location: comment.location.clone().unwrap_or_default().into(),
        review: review.into(),
        review_tone,
        blocks: markdown_blocks(&comment.body),
    }
}

pub fn commit_item(commit: &PullRequestCommit, now: i64) -> FileCommitItem {
    FileCommitItem {
        short_id: commit.id.chars().take(SHORT_ID).collect::<String>().into(),
        subject: commit.subject.as_str().into(),
        author: commit.author.as_str().into(),
        initials: initials(&commit.author, "").into(),
        date: relative_time(now, commit.authored_at.timestamp()).into(),
        date_tooltip: full_date(commit.authored_at).into(),
        renamed_from: "".into(),
    }
}

fn full_date(date: DateTime<Utc>) -> String {
    date.format("%Y-%m-%d %H:%M UTC").to_string()
}

pub fn number_view(value: u64) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::repository::pull_requests::fixtures::pull_request;

    #[test]
    fn rows_only_mention_reviews_and_checks_of_open_pull_requests() {
        let mut one = pull_request(1, "feature", "main");
        one.review_decision = Some(ReviewDecision::Approved);
        one.checks = Some(CheckState::Failed);
        let now = one.updated_at.timestamp() + 7200;
        let item = request_item(&one, "agent", now);
        assert_eq!(item.review.as_str(), "Approved");
        assert_eq!(item.checks.as_str(), "Checks failed");
        assert_eq!(item.updated.as_str(), "2h");
        one.state = PullRequestState::Merged;
        let item = request_item(&one, "", now);
        assert!(item.review.is_empty() && item.checks.is_empty());
        assert_eq!(item.state_tone, Tone::Accent);
    }

    #[test]
    fn the_filter_looks_at_numbers_authors_and_branches() {
        let one = pull_request(12, "feature/login", "main");
        for filter in ["", "#12", "change 12", "mona", "login"] {
            assert!(matches(&one, filter), "{filter}");
        }
        assert!(!matches(&one, "#13"));
    }

    #[test]
    fn forks_are_named_with_their_owner() {
        let mut one = pull_request(1, "main", "main");
        assert_eq!(head_name(&one), "main");
        one.is_from_fork = true;
        assert_eq!(head_name(&one), "team:main");
        one.head_owner = None;
        assert_eq!(head_name(&one), "deleted fork:main");
    }
}
