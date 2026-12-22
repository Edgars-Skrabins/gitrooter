use std::collections::HashSet;
use std::fmt::Write;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use crate::pull_request::{PullRequest, PullRequestDetails, PullRequestFilter, PullRequestPage};
use crate::pull_request_response::{
    BranchesResponse, CommitsResponse, DetailsResponse, FilesResponse, ListResponse,
    PullRequestAnswer, RequestedReviewers,
};
use crate::{Error, GitHubClient, RepositoryName, Result, http};

const BRANCHES_PER_QUERY: usize = 25;

const SUMMARY: &str = "
fragment summary on PullRequest {
  number title url state isDraft
  author { login }
  isCrossRepository
  headRepositoryOwner { login }
  headRefName headRefOid baseRefName
  createdAt updatedAt
  additions deletions changedFiles
  reviewDecision
  statusCheckRollup { state }
  labels(first: 10) { nodes { name } }
  files(first: 100) { pageInfo { hasNextPage endCursor } nodes { path } }
}";

const LIST: &str = "
query($owner: String!, $name: String!, $states: [PullRequestState!], $after: String) {
  repository(owner: $owner, name: $name) {
    defaultBranchRef { name }
    pullRequests(first: 25, after: $after, states: $states, orderBy: { field: UPDATED_AT, direction: DESC }) {
      totalCount
      pageInfo { hasNextPage endCursor }
      nodes { ...summary }
    }
  }
}";

const DETAILS: &str = "
query($owner: String!, $name: String!, $number: Int!) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      ...summary
      baseRefOid body mergeable mergeStateStatus
      mergedBy { login }
      commits(first: 100) {
        totalCount
        pageInfo { hasNextPage endCursor }
        nodes { ...commit }
      }
      reviews(last: 50) {
        pageInfo { hasPreviousPage }
        nodes {
          author { login }
          state body submittedAt
          comments(first: 100) { pageInfo { hasNextPage } nodes { path line body createdAt } }
        }
      }
      comments(last: 100) {
        pageInfo { hasPreviousPage }
        nodes { author { login } body createdAt }
      }
      status: statusCheckRollup {
        contexts(first: 100) {
          totalCount
          nodes {
            __typename
            ... on CheckRun { name status conclusion title detailsUrl checkSuite { workflowRun { workflow { name } } } }
            ... on StatusContext { context state description targetUrl }
          }
        }
      }
    }
  }
}";

const MORE_COMMITS: &str = "
query($owner: String!, $name: String!, $number: Int!, $after: String) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      commits(first: 100, after: $after) {
        pageInfo { hasNextPage endCursor }
        nodes { ...commit }
      }
    }
  }
}";

const MORE_FILES: &str = "
query($owner: String!, $name: String!, $number: Int!, $after: String) {
  repository(owner: $owner, name: $name) {
    pullRequest(number: $number) {
      files(first: 100, after: $after) {
        pageInfo { hasNextPage endCursor }
        nodes { path }
      }
    }
  }
}";

const COMMIT: &str = "
fragment commit on PullRequestCommit {
  commit { oid messageHeadline authoredDate author { name } }
}";

impl GitHubClient {
    pub async fn pull_requests(
        &self,
        repository: &RepositoryName,
        filter: PullRequestFilter,
        after: Option<&str>,
    ) -> Result<PullRequestPage> {
        let states = match filter {
            PullRequestFilter::Open => json!(["OPEN"]),
            PullRequestFilter::Closed => json!(["MERGED", "CLOSED"]),
        };
        let variables = json!({
            "owner": repository.owner,
            "name": repository.name,
            "states": states,
            "after": after,
        });
        let query = format!("{LIST}{SUMMARY}");
        let response: ListResponse = self.query_repository(&query, variables).await?;
        Ok(response.into())
    }

    pub async fn branch_pull_requests(
        &self,
        repository: &RepositoryName,
        branches: &[String],
    ) -> Result<Vec<PullRequest>> {
        let mut found = Vec::new();
        for branches in branches.chunks(BRANCHES_PER_QUERY) {
            let (query, variables) = branches_query(repository, branches);
            let response: BranchesResponse = self.query_repository(&query, variables).await?;
            found.extend(response.into_pull_requests());
        }
        let mut seen = HashSet::new();
        found.retain(|pull_request| seen.insert(pull_request.number));
        Ok(found)
    }

    pub async fn pull_request_details(
        &self,
        repository: &RepositoryName,
        number: u64,
    ) -> Result<PullRequestDetails> {
        let query = format!("{DETAILS}{SUMMARY}{COMMIT}");
        let response: DetailsResponse = self
            .query_pull_request(repository, number, &query, None)
            .await?;
        let requested = self.requested_reviewers(repository, number).await?;
        let (mut details, more) = response.into_details(requested);
        let mut after = more.commits;
        let query = format!("{MORE_COMMITS}{COMMIT}");
        while let Some(cursor) = after {
            let response: CommitsResponse = self
                .query_pull_request(repository, number, &query, Some(&cursor))
                .await?;
            let (commits, next) = response.into_page();
            details.commits.extend(commits);
            after = next.filter(|next| *next != cursor);
        }
        let mut after = more.files;
        while let Some(cursor) = after {
            let response: FilesResponse = self
                .query_pull_request(repository, number, MORE_FILES, Some(&cursor))
                .await?;
            let (paths, next) = response.into_page();
            details.summary.paths.extend(paths);
            after = next.filter(|next| *next != cursor);
        }
        Ok(details)
    }

    async fn query_pull_request<T: DeserializeOwned>(
        &self,
        repository: &RepositoryName,
        number: u64,
        query: &str,
        after: Option<&str>,
    ) -> Result<T> {
        let mut variables = json!({
            "owner": repository.owner,
            "name": repository.name,
            "number": number,
        });
        if let Some(after) = after {
            variables["after"] = json!(after);
        }
        let answer: PullRequestAnswer<T> = self.query_repository(query, variables).await?;
        answer.pull_request.ok_or_else(|| Error::Query {
            message: format!("{repository} has no pull request #{number}"),
        })
    }

    async fn requested_reviewers(
        &self,
        repository: &RepositoryName,
        number: u64,
    ) -> Result<RequestedReviewers> {
        let path = format!("/repos/{repository}/pulls/{number}/requested_reviewers");
        let response = self.get(&path).send().await?;
        Ok(http::check_status(response).await?.json().await?)
    }
}

fn branches_query(repository: &RepositoryName, branches: &[String]) -> (String, Value) {
    let mut variables = Map::new();
    variables.insert("owner".to_owned(), json!(repository.owner));
    variables.insert("name".to_owned(), json!(repository.name));
    let mut parameters = String::new();
    let mut fields = String::new();
    for (index, branch) in branches.iter().enumerate() {
        variables.insert(format!("b{index}"), json!(branch));
        let _ = write!(parameters, ", $b{index}: String!");
        let _ = writeln!(
            fields,
            "b{index}: pullRequests(headRefName: $b{index}, first: 5, orderBy: {{ field: CREATED_AT, direction: DESC }}) {{ nodes {{ ...summary }} }}"
        );
    }
    let query = format!(
        "query($owner: String!, $name: String!{parameters}) {{ repository(owner: $owner, name: $name) {{ {fields} }} }}{SUMMARY}"
    );
    (query, Value::Object(variables))
}
