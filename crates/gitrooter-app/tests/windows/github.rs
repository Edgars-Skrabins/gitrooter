use std::sync::Mutex;

use gitrooter_github::{GitHubAuth, GitHubConfig, Result, SecretToken, TokenStore};
use serde_json::{Value, json};
use wiremock::matchers::{body_string_contains, header, method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::fixture::Fixture;

const ACCOUNT_ID: u64 = 7;
const LOWEST_PRIORITY: u8 = u8::MAX;
const REMOTE: &str = "https://github.com/team/app.git";

struct MemoryTokenStore {
    token: Mutex<Option<SecretToken>>,
}

impl TokenStore for MemoryTokenStore {
    fn save(&self, _account_id: u64, token: &SecretToken) -> Result<()> {
        *self.token.lock().unwrap() = Some(token.clone());
        Ok(())
    }

    fn load(&self, _account_id: u64) -> Result<Option<SecretToken>> {
        Ok(self.token.lock().unwrap().clone())
    }

    fn delete(&self, _account_id: u64) -> Result<()> {
        *self.token.lock().unwrap() = None;
        Ok(())
    }

    fn former_account(&self) -> Result<Option<u64>> {
        Ok(self.token.lock().unwrap().as_ref().map(|_| ACCOUNT_ID))
    }
}

pub fn auth(api_base: String, token: Option<&str>) -> GitHubAuth {
    let token = token.map(|token| SecretToken::new(token.to_owned()));
    let store = MemoryTokenStore {
        token: Mutex::new(token),
    };
    GitHubAuth::new(GitHubConfig { api_base }, Box::new(store))
}

pub struct Stack {
    base: String,
    first: String,
    second: String,
}

impl Stack {
    pub fn new(fixture: &Fixture) -> Stack {
        fixture.git(&["remote", "add", "origin", REMOTE]);
        let base = fixture.git(&["rev-parse", "HEAD"]);
        let commit = |branch: &str, line: &str, message: &str| {
            fixture.git(&["checkout", "-q", "-b", branch]);
            fixture.write("notes.txt", &format!("first\n{line}\nthird\n"));
            fixture.commit(message);
            fixture.git(&["rev-parse", "HEAD"])
        };
        let first = commit("login", "login form", "added login form");
        let second = commit("logout", "logout button", "added logout button");
        fixture.git(&["checkout", "-q", "main"]);
        fixture.git(&["worktree", "add", "-q", "../agent", "logout"]);
        Stack {
            base,
            first,
            second,
        }
    }

    fn login(&self) -> Value {
        summary(1, "Add login", ("login", "main"), &self.first)
    }

    fn logout(&self) -> Value {
        summary(2, "Add logout", ("logout", "login"), &self.second)
    }

    pub async fn serve(&self) -> MockServer {
        let server = MockServer::start().await;
        let page = |pull_request: Value, next: Option<&str>| {
            json!({
                "defaultBranchRef": { "name": "main" },
                "pullRequests": {
                    "totalCount": 2,
                    "pageInfo": { "hasNextPage": next.is_some(), "endCursor": next },
                    "nodes": [pull_request]
                }
            })
        };
        answer(&server, "\"after\":\"more\"", page(self.login(), None)).await;
        answer(
            &server,
            "defaultBranchRef",
            page(self.logout(), Some("more")),
        )
        .await;
        let local = json!({
            "b0": { "nodes": [self.logout()] }, "b1": { "nodes": [self.login()] }
        });
        answer(&server, "$b0: String!", local).await;
        let commits = |ids: &[(&str, &str)]| {
            let nodes: Vec<Value> = ids
                .iter()
                .map(|(id, subject)| commit(id, subject))
                .collect();
            json!({ "totalCount": nodes.len(), "nodes": nodes })
        };
        let login = details(
            self.login(),
            &self.base,
            commits(&[(&self.first, "added login form")]),
        );
        let logout = details(
            self.logout(),
            &self.first,
            commits(&[(&self.second, "added logout button")]),
        );
        answer(&server, "\"number\":1", json!({ "pullRequest": login })).await;
        answer(&server, "\"number\":2", json!({ "pullRequest": logout })).await;
        Mock::given(method("GET"))
            .and(path_regex("requested_reviewers$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "users": [{ "login": "hubot" }], "teams": []
            })))
            .mount(&server)
            .await;
        server
    }
}

pub async fn serve_release(server: &MockServer, tag: &str) {
    Mock::given(method("GET"))
        .and(path_regex("/repos/.+/releases/latest$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "tag_name": tag,
            "html_url": "https://github.com/release",
            "assets": [{
                "name": "gitrooter_999.0.0_x64-portable.exe",
                "browser_download_url": "https://github.com/portable.exe",
                "size": 1,
                "digest": "sha256:0"
            }]
        })))
        .mount(server)
        .await;
}

async fn answer(server: &MockServer, asked: &str, repository: Value) {
    let body = json!({ "data": { "repository": repository } });
    Mock::given(method("POST"))
        .and(body_string_contains(asked))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

fn summary(number: u64, title: &str, (head, base): (&str, &str), commit: &str) -> Value {
    json!({
        "number": number, "title": title,
        "url": format!("https://github.com/team/app/pull/{number}"),
        "state": "OPEN", "isDraft": false, "author": { "login": "mona" },
        "isCrossRepository": false, "headRepositoryOwner": { "login": "team" },
        "headRefName": head, "headRefOid": commit, "baseRefName": base,
        "createdAt": "2026-01-02T03:04:05Z", "updatedAt": "2026-01-03T03:04:05Z",
        "additions": 1, "deletions": 1, "changedFiles": 1,
        "reviewDecision": null, "statusCheckRollup": { "state": "SUCCESS" },
        "labels": { "nodes": [] }, "files": { "nodes": [{ "path": "notes.txt" }] }
    })
}

fn commit(id: &str, subject: &str) -> Value {
    json!({ "commit": {
        "oid": id, "messageHeadline": subject,
        "authoredDate": "2026-01-02T03:04:05Z", "author": { "name": "Mona" }
    }})
}

fn details(mut summary: Value, base: &str, commits: Value) -> Value {
    let more = json!({
        "baseRefOid": base,
        "body": "## Why\nPeople asked for **this**.",
        "mergeable": "MERGEABLE", "mergeStateStatus": "CLEAN", "mergedBy": null,
        "commits": commits,
        "reviews": { "nodes": [] },
        "comments": { "nodes": [{
            "author": { "login": "hubot" }, "body": "Looks good",
            "createdAt": "2026-01-02T03:04:05Z"
        }]},
        "status": { "contexts": { "totalCount": 1, "nodes": [{
            "__typename": "StatusContext", "context": "build", "state": "SUCCESS",
            "description": null, "targetUrl": null
        }]}}
    });
    summary
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    summary
}

pub async fn serve_account(server: &MockServer, token: &str, login: &str) {
    Mock::given(path_regex("^/user"))
        .respond_with(ResponseTemplate::new(401))
        .with_priority(LOWEST_PRIORITY)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/user"))
        .and(header("authorization", format!("Bearer {token}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": ACCOUNT_ID, "login": login, "name": "Mona", "avatar_url": ""
        })))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/user/repos"))
        .and(header("authorization", format!("Bearer {token}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(server)
        .await;
}
