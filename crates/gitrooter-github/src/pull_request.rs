use chrono::{DateTime, Utc};
use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestFilter {
    Open,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PullRequestState {
    Open,
    Closed,
    Merged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReviewDecision {
    Approved,
    ChangesRequested,
    ReviewRequired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckState {
    Failed,
    Running,
    Passed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: PullRequestState,
    pub is_draft: bool,
    pub author: String,
    pub head_owner: Option<String>,
    pub head_branch: String,
    pub head_commit: String,
    pub base_branch: String,
    pub is_from_fork: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub additions: usize,
    pub deletions: usize,
    pub changed_files: usize,
    pub review_decision: Option<ReviewDecision>,
    pub checks: Option<CheckState>,
    pub labels: Vec<String>,
    pub paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestPage {
    pub pull_requests: Vec<PullRequest>,
    pub total: usize,
    pub next: Option<String>,
    pub default_branch: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeStatus {
    Ready,
    Conflicts,
    Behind,
    Blocked,
    ChecksNotPassed,
    Draft,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewState {
    Requested,
    Approved,
    ChangesRequested,
    Commented,
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reviewer {
    pub name: String,
    pub is_team: bool,
    pub state: ReviewState,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub description: String,
    pub state: CheckState,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestCommit {
    pub id: String,
    pub subject: String,
    pub author: String,
    pub authored_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub author: String,
    pub body: String,
    pub location: Option<String>,
    pub review: Option<ReviewState>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestDetails {
    pub summary: PullRequest,
    pub base_commit: String,
    pub body: String,
    pub merge_status: MergeStatus,
    pub merged_by: Option<String>,
    pub reviewers: Vec<Reviewer>,
    pub checks: Vec<Check>,
    pub total_checks: usize,
    pub commits: Vec<PullRequestCommit>,
    pub total_commits: usize,
    pub comments: Vec<Comment>,
    pub has_older_comments: bool,
}
