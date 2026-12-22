use gitrooter_github::{
    CheckState, Error, GitHubClient, GitHubConfig, MergeStatus, PullRequestDetails,
    PullRequestFilter, PullRequestState, RepositoryName, ReviewState, SecretToken,
};
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const TOKEN: &str = "gho_test_token";
const REVIEWERS_PATH: &str = "/repos/octocat/hello/pulls/7/requested_reviewers";

fn client(server: &MockServer) -> GitHubClient {
    let config = GitHubConfig {
        api_base: server.uri(),
    };
    GitHubClient::new(config, SecretToken::new(TOKEN.to_string()))
}

fn hello() -> RepositoryName {
    RepositoryName::new("octocat", "hello")
}

fn summary(number: u64) -> Value {
    json!({
        "number": number,
        "title": format!("Change {number}"),
        "url": format!("https://github.com/octocat/hello/pull/{number}"),
        "state": "OPEN",
        "isDraft": false,
        "author": { "login": "octocat" },
        "isCrossRepository": false,
        "headRepositoryOwner": { "login": "octocat" },
        "headRefName": format!("change-{number}"),
        "headRefOid": "1".repeat(40),
        "baseRefName": "main",
        "createdAt": "2026-01-02T03:04:05Z",
        "updatedAt": "2026-01-03T03:04:05Z",
        "additions": 5,
        "deletions": 2,
        "changedFiles": 1,
        "reviewDecision": "REVIEW_REQUIRED",
        "statusCheckRollup": { "state": "FAILURE" },
        "labels": { "nodes": [{ "name": "bug" }] },
        "files": { "nodes": [{ "path": "src/main.rs" }] }
    })
}

fn repository(fields: Value) -> Value {
    json!({ "data": { "repository": fields } })
}

fn commit(subject: &str) -> Value {
    json!({ "commit": {
        "oid": "2".repeat(40),
        "messageHeadline": subject,
        "authoredDate": "2026-01-02T03:04:05Z",
        "author": { "name": "Mona" }
    }})
}

fn details() -> Value {
    let mut details = summary(7);
    let more = json!({
        "baseRefOid": "3".repeat(40),
        "body": "What it does",
        "mergeable": "MERGEABLE",
        "mergeStateStatus": "BLOCKED",
        "mergedBy": null,
        "commits": {
            "totalCount": 1,
            "pageInfo": { "hasNextPage": false, "endCursor": null },
            "nodes": [commit("first")]
        },
        "reviews": { "pageInfo": { "hasPreviousPage": false }, "nodes": [] },
        "comments": { "pageInfo": { "hasPreviousPage": false }, "nodes": [] },
        "status": null
    });
    details
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    details
}

async fn answer(server: &MockServer, body: Value) {
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(header("authorization", format!("Bearer {TOKEN}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

async fn answer_reviewers(server: &MockServer, users: &[&str], teams: &[&str]) {
    let users: Vec<Value> = users
        .iter()
        .map(|login| json!({ "login": login }))
        .collect();
    let teams: Vec<Value> = teams.iter().map(|name| json!({ "name": name })).collect();
    Mock::given(method("GET"))
        .and(path(REVIEWERS_PATH))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "users": users, "teams": teams })),
        )
        .mount(server)
        .await;
}

async fn load_details(details: Value) -> PullRequestDetails {
    let server = MockServer::start().await;
    answer(&server, repository(json!({ "pullRequest": details }))).await;
    answer_reviewers(&server, &["hubot"], &["Core team"]).await;
    client(&server)
        .pull_request_details(&hello(), 7)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_page_lists_pull_requests_and_where_to_go_on() {
    let server = MockServer::start().await;
    let page = repository(
        json!({ "defaultBranchRef": { "name": "main" }, "pullRequests": {
            "totalCount": 80,
            "pageInfo": { "hasNextPage": true, "endCursor": "next" },
            "nodes": [summary(1), null]
        }}),
    );
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_partial_json(json!({ "variables": {
            "owner": "octocat", "name": "hello", "states": ["MERGED", "CLOSED"], "after": "here"
        }})))
        .respond_with(ResponseTemplate::new(200).set_body_json(page))
        .expect(1)
        .mount(&server)
        .await;
    let page = client(&server)
        .pull_requests(&hello(), PullRequestFilter::Closed, Some("here"))
        .await
        .unwrap();
    assert_eq!(page.total, 80);
    assert_eq!(page.default_branch.as_deref(), Some("main"));
    assert_eq!(page.next.as_deref(), Some("next"));
    let [pull_request] = page.pull_requests.as_slice() else {
        panic!("expected one pull request");
    };
    assert_eq!(pull_request.state, PullRequestState::Open);
    assert_eq!(pull_request.head_branch, "change-1");
    assert_eq!(pull_request.checks, Some(CheckState::Failed));
    assert_eq!(pull_request.labels, ["bug"]);
    assert_eq!(pull_request.paths, ["src/main.rs"]);
}

#[tokio::test]
async fn missing_authors_forks_and_checks_are_accepted() {
    let server = MockServer::start().await;
    let mut deleted = summary(1);
    for field in [
        "author",
        "headRepositoryOwner",
        "reviewDecision",
        "statusCheckRollup",
        "labels",
        "files",
    ] {
        deleted[field] = Value::Null;
    }
    let mut body = repository(json!({ "pullRequests": { "totalCount": 1, "nodes": [deleted] } }));
    body["errors"] = json!([{ "message": "Resource not accessible by personal access token" }]);
    answer(&server, body).await;
    let page = client(&server)
        .pull_requests(&hello(), PullRequestFilter::Open, None)
        .await
        .unwrap();
    assert_eq!(page.pull_requests[0].author, "ghost");
    assert_eq!(page.pull_requests[0].head_owner, None);
    assert_eq!(page.pull_requests[0].checks, None);
    assert_eq!(page.next, None);
}

#[tokio::test]
async fn branches_are_passed_as_variables_and_asked_for_in_groups() {
    let server = MockServer::start().await;
    let found = repository(json!({
        "b0": { "nodes": [summary(1), summary(2)] },
        "b1": { "nodes": [summary(2)] }
    }));
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(found))
        .expect(2)
        .mount(&server)
        .await;
    let branches: Vec<String> = (0..30).map(|number| format!("agent\"{number}")).collect();
    let found = client(&server)
        .branch_pull_requests(&hello(), &branches)
        .await
        .unwrap();
    let numbers: Vec<u64> = found.iter().map(|found| found.number).collect();
    assert_eq!(numbers, [1, 2]);
    let requests = server.received_requests().await.unwrap();
    let sent: Value = requests[0].body_json().unwrap();
    assert_eq!(sent["variables"]["b0"], "agent\"0");
    assert!(!sent["query"].as_str().unwrap().contains("agent"));
}

#[tokio::test]
async fn details_combine_reviews_requests_and_checks() {
    let mut pull_request = details();
    let review = |author: &str, state: &str, body: &str, day: u32| {
        json!({
            "author": { "login": author }, "state": state, "body": body,
            "submittedAt": format!("2026-01-{day:02}T00:00:00Z"),
            "comments": { "nodes": [] }
        })
    };
    let mut line_review = review("mona", "COMMENTED", "", 6);
    line_review["comments"]["nodes"] = json!([{
        "path": "src/main.rs", "line": 12, "body": "Why?", "createdAt": "2026-01-06T00:00:00Z"
    }]);
    pull_request["reviews"]["nodes"] = json!([
        review("mona", "APPROVED", "Nice", 5),
        line_review,
        review("octocat", "COMMENTED", "Thanks", 7),
        review("hubot", "CHANGES_REQUESTED", "", 4)
    ]);
    pull_request["comments"]["nodes"] = json!([
        { "author": null, "body": "Hello", "createdAt": "2026-01-01T00:00:00Z" }
    ]);
    pull_request["status"] = json!({ "contexts": { "totalCount": 3, "nodes": [
        { "__typename": "CheckRun", "name": "test", "status": "COMPLETED", "conclusion": "SUCCESS",
          "title": null, "detailsUrl": "https://example.com/1",
          "checkSuite": { "workflowRun": { "workflow": { "name": "Build" } } } },
        { "__typename": "CheckRun", "name": "lint", "status": "IN_PROGRESS", "conclusion": null,
          "title": null, "detailsUrl": null, "checkSuite": null },
        { "__typename": "StatusContext", "context": "deploy", "state": "ERROR",
          "description": "No space", "targetUrl": null }
    ]}});
    let details = load_details(pull_request).await;
    let reviewers: Vec<(&str, ReviewState, bool)> = details
        .reviewers
        .iter()
        .map(|reviewer| (reviewer.name.as_str(), reviewer.state, reviewer.is_team))
        .collect();
    assert_eq!(
        reviewers,
        [
            ("mona", ReviewState::Approved, false),
            ("hubot", ReviewState::Requested, false),
            ("Core team", ReviewState::Requested, true),
        ]
    );
    let checks: Vec<(&str, CheckState)> = details
        .checks
        .iter()
        .map(|check| (check.name.as_str(), check.state))
        .collect();
    assert_eq!(
        checks,
        [
            ("deploy", CheckState::Failed),
            ("lint", CheckState::Running),
            ("Build / test", CheckState::Passed),
        ]
    );
    let comments: Vec<(&str, &str)> = details
        .comments
        .iter()
        .map(|comment| (comment.author.as_str(), comment.body.as_str()))
        .collect();
    assert_eq!(
        comments,
        [
            ("ghost", "Hello"),
            ("hubot", ""),
            ("mona", "Nice"),
            ("mona", "Why?"),
            ("octocat", "Thanks"),
        ]
    );
    assert_eq!(
        details.comments[3].location.as_deref(),
        Some("src/main.rs:12")
    );
    assert_eq!(details.merge_status, MergeStatus::Blocked);
}

#[tokio::test]
async fn reviews_with_unread_line_comments_are_reported() {
    let complete = load_details(details()).await;
    assert!(!complete.has_more_comments);
    let mut pull_request = details();
    pull_request["reviews"]["nodes"] = json!([{
        "author": { "login": "mona" }, "state": "COMMENTED", "body": "",
        "submittedAt": "2026-01-06T00:00:00Z",
        "comments": { "pageInfo": { "hasNextPage": true }, "nodes": [] }
    }]);
    assert!(load_details(pull_request).await.has_more_comments);
}

#[tokio::test]
async fn conflicts_win_over_other_merge_states() {
    let mut pull_request = details();
    pull_request["mergeable"] = json!("CONFLICTING");
    let details = load_details(pull_request).await;
    assert_eq!(details.merge_status, MergeStatus::Conflicts);
}

#[tokio::test]
async fn long_pull_requests_load_all_commits_and_files() {
    let server = MockServer::start().await;
    let next = repository(json!({ "pullRequest": { "commits": {
        "pageInfo": { "hasNextPage": false, "endCursor": "two" },
        "nodes": [commit("second")]
    }}}));
    Mock::given(method("POST"))
        .and(body_partial_json(
            json!({ "variables": { "after": "one" } }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(next))
        .mount(&server)
        .await;
    let next = repository(json!({ "pullRequest": { "files": {
        "pageInfo": { "hasNextPage": false, "endCursor": null },
        "nodes": [{ "path": "src/last.rs" }]
    }}}));
    Mock::given(method("POST"))
        .and(body_partial_json(
            json!({ "variables": { "after": "files" } }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(next))
        .mount(&server)
        .await;
    let mut pull_request = details();
    pull_request["files"]["pageInfo"] = json!({ "hasNextPage": true, "endCursor": "files" });
    pull_request["commits"]["pageInfo"] = json!({ "hasNextPage": true, "endCursor": "one" });
    Mock::given(method("POST"))
        .and(body_string_contains("mergeStateStatus"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(repository(json!({ "pullRequest": pull_request }))),
        )
        .mount(&server)
        .await;
    answer_reviewers(&server, &[], &[]).await;
    let details = client(&server)
        .pull_request_details(&hello(), 7)
        .await
        .unwrap();
    let subjects: Vec<&str> = details
        .commits
        .iter()
        .map(|commit| commit.subject.as_str())
        .collect();
    assert_eq!(subjects, ["first", "second"]);
    assert_eq!(details.summary.paths, ["src/main.rs", "src/last.rs"]);
}

#[tokio::test]
async fn errors_inside_a_successful_answer_are_reported() {
    for (kind, message) in [
        ("NOT_FOUND", "Could not resolve to a Repository"),
        ("RATE_LIMITED", "API rate limit exceeded"),
    ] {
        let server = MockServer::start().await;
        let body = json!({
            "data": { "repository": null },
            "errors": [{ "type": kind, "message": message }]
        });
        answer(&server, body).await;
        let error = client(&server)
            .pull_requests(&hello(), PullRequestFilter::Open, None)
            .await
            .unwrap_err();
        match error {
            Error::RateLimited { .. } => assert_eq!(kind, "RATE_LIMITED"),
            Error::Query { message: shown } => assert_eq!(shown, message),
            other => panic!("unexpected error {other}"),
        }
    }
}
