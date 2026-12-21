use chrono::{TimeZone, Utc};
use gitrooter_github::{PullRequest, PullRequestState};

pub fn pull_request(number: u64, head: &str, base: &str) -> PullRequest {
    let created_at = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
    PullRequest {
        number,
        title: format!("Change {number}"),
        url: format!("https://github.com/team/app/pull/{number}"),
        state: PullRequestState::Open,
        is_draft: false,
        author: "mona".to_owned(),
        head_owner: Some("team".to_owned()),
        head_branch: head.to_owned(),
        head_commit: "1".repeat(40),
        base_branch: base.to_owned(),
        is_from_fork: false,
        created_at,
        updated_at: created_at,
        additions: 1,
        deletions: 0,
        changed_files: 1,
        review_decision: None,
        checks: None,
        labels: Vec::new(),
        paths: Vec::new(),
    }
}
