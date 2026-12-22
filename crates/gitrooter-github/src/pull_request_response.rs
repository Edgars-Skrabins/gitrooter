use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::pull_request::{
    Check, CheckState, Comment, MergeStatus, PullRequest, PullRequestCommit, PullRequestDetails,
    PullRequestPage, PullRequestState, ReviewDecision, ReviewState, Reviewer,
};

const DELETED_USER: &str = "ghost";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Nodes<T> {
    #[serde(default)]
    total_count: usize,
    #[serde(default)]
    page_info: PageInfo,
    nodes: Option<Vec<Option<T>>>,
}

impl<T> Nodes<T> {
    fn into_items(self) -> Vec<T> {
        self.nodes.into_iter().flatten().flatten().collect()
    }
}

fn items<T>(nodes: Option<Nodes<T>>) -> Vec<T> {
    nodes.map(Nodes::into_items).unwrap_or_default()
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PageInfo {
    has_next_page: bool,
    has_previous_page: bool,
    end_cursor: Option<String>,
}

impl PageInfo {
    fn next(&self) -> Option<String> {
        self.end_cursor.clone().filter(|_| self.has_next_page)
    }
}

#[derive(Deserialize)]
struct Actor {
    login: String,
}

fn login(actor: Option<Actor>) -> String {
    actor.map_or_else(|| DELETED_USER.to_owned(), |actor| actor.login)
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct ChangedPath {
    path: String,
}

#[derive(Deserialize)]
struct Rollup {
    state: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SummaryResponse {
    number: u64,
    title: String,
    url: String,
    state: PullRequestState,
    is_draft: bool,
    author: Option<Actor>,
    is_cross_repository: bool,
    head_repository_owner: Option<Actor>,
    head_ref_name: String,
    head_ref_oid: String,
    base_ref_name: String,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    additions: usize,
    deletions: usize,
    changed_files: usize,
    review_decision: Option<ReviewDecision>,
    status_check_rollup: Option<Rollup>,
    labels: Option<Nodes<Named>>,
    files: Option<Nodes<ChangedPath>>,
}

impl From<SummaryResponse> for PullRequest {
    fn from(response: SummaryResponse) -> Self {
        Self {
            number: response.number,
            title: response.title,
            url: response.url,
            state: response.state,
            is_draft: response.is_draft,
            author: login(response.author),
            head_owner: response.head_repository_owner.map(|owner| owner.login),
            head_branch: response.head_ref_name,
            head_commit: response.head_ref_oid,
            base_branch: response.base_ref_name,
            is_from_fork: response.is_cross_repository,
            created_at: response.created_at,
            updated_at: response.updated_at,
            additions: response.additions,
            deletions: response.deletions,
            changed_files: response.changed_files,
            review_decision: response.review_decision,
            checks: response
                .status_check_rollup
                .map(|rollup| check_state(&rollup.state)),
            labels: items(response.labels)
                .into_iter()
                .map(|label| label.name)
                .collect(),
            paths: items(response.files)
                .into_iter()
                .map(|file| file.path)
                .collect(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListResponse {
    default_branch_ref: Option<Named>,
    pull_requests: Nodes<SummaryResponse>,
}

impl From<ListResponse> for PullRequestPage {
    fn from(response: ListResponse) -> Self {
        Self {
            default_branch: response.default_branch_ref.map(|branch| branch.name),
            total: response.pull_requests.total_count,
            next: response.pull_requests.page_info.next(),
            pull_requests: response
                .pull_requests
                .into_items()
                .into_iter()
                .map(PullRequest::from)
                .collect(),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct BranchesResponse(BTreeMap<String, Nodes<SummaryResponse>>);

impl BranchesResponse {
    pub(crate) fn into_pull_requests(self) -> Vec<PullRequest> {
        self.0
            .into_values()
            .flat_map(Nodes::into_items)
            .map(PullRequest::from)
            .collect()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PullRequestAnswer<T> {
    pub(crate) pull_request: Option<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DetailsResponse {
    #[serde(flatten)]
    summary: SummaryResponse,
    base_ref_oid: String,
    body: String,
    mergeable: String,
    merge_state_status: String,
    merged_by: Option<Actor>,
    commits: Nodes<CommitNode>,
    reviews: Option<Nodes<ReviewResponse>>,
    comments: Nodes<CommentResponse>,
    status: Option<ChecksResponse>,
}

#[derive(Deserialize)]
struct ChecksResponse {
    contexts: Nodes<CheckResponse>,
}

#[derive(Deserialize)]
struct CommitNode {
    commit: CommitResponse,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommitResponse {
    oid: String,
    message_headline: String,
    authored_date: DateTime<Utc>,
    author: Option<CommitAuthor>,
}

#[derive(Deserialize)]
struct CommitAuthor {
    name: Option<String>,
}

impl From<CommitNode> for PullRequestCommit {
    fn from(CommitNode { commit }: CommitNode) -> Self {
        Self {
            id: commit.oid,
            subject: commit.message_headline,
            author: commit
                .author
                .and_then(|author| author.name)
                .unwrap_or_default(),
            authored_at: commit.authored_date,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReviewResponse {
    author: Option<Actor>,
    state: String,
    body: String,
    submitted_at: Option<DateTime<Utc>>,
    comments: Option<Nodes<LineCommentResponse>>,
}

impl ReviewResponse {
    fn has_more_comments(&self) -> bool {
        self.comments
            .as_ref()
            .is_some_and(|comments| comments.page_info.has_next_page)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LineCommentResponse {
    path: String,
    line: Option<u64>,
    body: String,
    created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CommentResponse {
    author: Option<Actor>,
    body: String,
    created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum CheckResponse {
    #[serde(rename_all = "camelCase")]
    CheckRun {
        name: String,
        status: String,
        conclusion: Option<String>,
        title: Option<String>,
        details_url: Option<String>,
        check_suite: Option<CheckSuite>,
    },
    #[serde(rename_all = "camelCase")]
    StatusContext {
        context: String,
        state: String,
        description: Option<String>,
        target_url: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckSuite {
    workflow_run: Option<WorkflowRun>,
}

#[derive(Deserialize)]
struct WorkflowRun {
    workflow: Named,
}

impl From<CheckResponse> for Check {
    fn from(response: CheckResponse) -> Self {
        match response {
            CheckResponse::CheckRun {
                name,
                status,
                conclusion,
                title,
                details_url,
                check_suite,
            } => {
                let workflow = check_suite
                    .and_then(|suite| suite.workflow_run)
                    .map(|run| run.workflow.name);
                Check {
                    name: match workflow {
                        Some(workflow) => format!("{workflow} / {name}"),
                        None => name,
                    },
                    description: title.unwrap_or_default(),
                    state: check_state(conclusion.as_deref().unwrap_or(&status)),
                    url: details_url,
                }
            }
            CheckResponse::StatusContext {
                context,
                state,
                description,
                target_url,
            } => Check {
                name: context,
                description: description.unwrap_or_default(),
                state: check_state(&state),
                url: target_url,
            },
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct RequestedReviewers {
    users: Vec<Actor>,
    teams: Vec<Named>,
}

pub(crate) struct NextPages {
    pub(crate) commits: Option<String>,
    pub(crate) files: Option<String>,
}

#[derive(Deserialize)]
pub(crate) struct FilesResponse {
    files: Nodes<ChangedPath>,
}

impl FilesResponse {
    pub(crate) fn into_page(self) -> (Vec<String>, Option<String>) {
        let next = self.files.page_info.next();
        let paths = self.files.into_items();
        (paths.into_iter().map(|file| file.path).collect(), next)
    }
}

#[derive(Deserialize)]
pub(crate) struct CommitsResponse {
    commits: Nodes<CommitNode>,
}

impl CommitsResponse {
    pub(crate) fn into_page(self) -> (Vec<PullRequestCommit>, Option<String>) {
        commit_page(self.commits)
    }
}

fn commit_page(nodes: Nodes<CommitNode>) -> (Vec<PullRequestCommit>, Option<String>) {
    let next = nodes.page_info.next();
    let commits = nodes.into_items().into_iter().map(Into::into).collect();
    (commits, next)
}

impl DetailsResponse {
    pub(crate) fn into_details(
        self,
        requested: RequestedReviewers,
    ) -> (PullRequestDetails, NextPages) {
        let next_files = self
            .summary
            .files
            .as_ref()
            .and_then(|files| files.page_info.next());
        let summary = PullRequest::from(self.summary);
        let total_commits = self.commits.total_count;
        let (commits, next_commits) = commit_page(self.commits);
        let older_reviews = self
            .reviews
            .as_ref()
            .is_some_and(|reviews| reviews.page_info.has_previous_page);
        let older_comments = self.comments.page_info.has_previous_page;
        let reviews = items(self.reviews);
        let unread_lines = reviews.iter().any(ReviewResponse::has_more_comments);
        let reviewers = reviewers(&reviews, requested, &summary.author);
        let comments = conversation(self.comments.into_items(), reviews);
        let contexts = self.status.map(|status| status.contexts);
        let total_checks = contexts.as_ref().map_or(0, |contexts| contexts.total_count);
        let mut checks: Vec<Check> = items(contexts).into_iter().map(Check::from).collect();
        checks.sort_by_key(|check| check.state as usize);
        let details = PullRequestDetails {
            base_commit: self.base_ref_oid,
            body: self.body,
            merge_status: merge_status(&self.mergeable, &self.merge_state_status),
            merged_by: self.merged_by.map(|actor| actor.login),
            reviewers,
            checks,
            total_checks,
            commits,
            total_commits,
            comments,
            has_more_comments: older_comments || older_reviews || unread_lines,
            summary,
        };
        let next = NextPages {
            commits: next_commits,
            files: next_files,
        };
        (details, next)
    }
}

fn check_state(state: &str) -> CheckState {
    match state {
        "SUCCESS" => CheckState::Passed,
        "NEUTRAL" | "SKIPPED" | "STALE" => CheckState::Skipped,
        "FAILURE" | "ERROR" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE" => {
            CheckState::Failed
        }
        _ => CheckState::Running,
    }
}

fn merge_status(mergeable: &str, state: &str) -> MergeStatus {
    match (mergeable, state) {
        ("CONFLICTING", _) | (_, "DIRTY") => MergeStatus::Conflicts,
        (_, "CLEAN" | "HAS_HOOKS") => MergeStatus::Ready,
        (_, "BEHIND") => MergeStatus::Behind,
        (_, "BLOCKED") => MergeStatus::Blocked,
        (_, "UNSTABLE") => MergeStatus::ChecksNotPassed,
        (_, "DRAFT") => MergeStatus::Draft,
        _ => MergeStatus::Unknown,
    }
}

fn review_state(state: &str) -> Option<ReviewState> {
    match state {
        "APPROVED" => Some(ReviewState::Approved),
        "CHANGES_REQUESTED" => Some(ReviewState::ChangesRequested),
        "DISMISSED" => Some(ReviewState::Dismissed),
        "COMMENTED" => Some(ReviewState::Commented),
        _ => None,
    }
}

fn reviewers(
    reviews: &[ReviewResponse],
    requested: RequestedReviewers,
    author: &str,
) -> Vec<Reviewer> {
    let mut reviewers: Vec<Reviewer> = Vec::new();
    for review in reviews {
        let (Some(actor), Some(state)) = (&review.author, review_state(&review.state)) else {
            continue;
        };
        if actor.login == author {
            continue;
        }
        let known = reviewers
            .iter_mut()
            .find(|reviewer| reviewer.name == actor.login);
        match known {
            Some(known) if state != ReviewState::Commented => known.state = state,
            Some(_) => {}
            None => reviewers.push(Reviewer {
                name: actor.login.clone(),
                is_team: false,
                state,
            }),
        }
    }
    for user in requested.users {
        reviewers.retain(|reviewer| reviewer.name != user.login);
        reviewers.push(Reviewer {
            name: user.login,
            is_team: false,
            state: ReviewState::Requested,
        });
    }
    reviewers.extend(requested.teams.into_iter().map(|team| Reviewer {
        name: team.name,
        is_team: true,
        state: ReviewState::Requested,
    }));
    reviewers
}

fn conversation(comments: Vec<CommentResponse>, reviews: Vec<ReviewResponse>) -> Vec<Comment> {
    let mut conversation: Vec<Comment> = comments
        .into_iter()
        .map(|comment| Comment {
            author: login(comment.author),
            body: comment.body,
            location: None,
            review: None,
            created_at: comment.created_at,
        })
        .collect();
    for review in reviews {
        let state = review_state(&review.state)
            .filter(|state| !review.body.is_empty() || *state != ReviewState::Commented);
        let author = login(review.author);
        if let (Some(created_at), Some(state)) = (review.submitted_at, state) {
            conversation.push(Comment {
                author: author.clone(),
                body: review.body,
                location: None,
                review: Some(state),
                created_at,
            });
        }
        conversation.extend(items(review.comments).into_iter().map(|line| Comment {
            author: author.clone(),
            body: line.body,
            location: Some(match line.line {
                Some(number) => format!("{}:{number}", line.path),
                None => line.path,
            }),
            review: None,
            created_at: line.created_at,
        }));
    }
    conversation.sort_by_key(|comment| comment.created_at);
    conversation
}
