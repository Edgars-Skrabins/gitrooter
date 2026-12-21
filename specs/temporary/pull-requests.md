# Temporary — Pull request viewer

Delete this file once the work is merged.

## Goal

Read pull requests without leaving the app: what they say, their commits, their full diff, who reviews them, whether they can merge. And see which pull requests belong together across the branches and worktrees of this repository.

View only. Commenting, approving, merging and creating pull requests are not part of this.

## Where it lives

A fourth Workspace entry, "Pull requests" (Ctrl+4).

- **List:** Open, Local (pull requests of the branches in this repository, in any state) and Closed. Filter by title, number, author or branch. 25 at a time, "Show more" loads more.
- **Header:** title, number, state, author, branches, Copy link, Open on GitHub.
- **Overview:** whether it can merge, reviewers, checks, related pull requests, description, conversation.
- **Commits:** the commits and the change of the selected one.
- **Files:** the full diff in the shared diff pane.

With more than one GitHub remote a selector picks the repository. `upstream` comes first, then `origin`.

## Related pull requests

- **Builds on / Built on by:** the base branch of one is the head branch of the other, followed in both directions.
- **Same branch:** another pull request from the same branch.
- **Same files:** open pull requests that change the same files, most shared files first. Only the pull requests loaded in the list are compared until "Compare with all open pull requests" loads the rest.

A pull request belongs to a local branch when its head has the same owner and branch name as the branch's upstream. Without an upstream, the branch name and the owner of `origin` are used. A fork's `main` is never taken for the local `main`.

Worktree rows, the worktree header and the branches in the sidebar show the number of their pull request and lead to it. The Overview names the worktree that has the branch checked out and whether the local branch has the same commit.

## GitHub layer

GraphQL for the list and the details, REST for the requested reviewers, because reading team names over GraphQL needs the extra `read:org` permission.

```rust
pub async fn pull_requests(&self, repository: &RepositoryName, filter: PullRequestFilter, after: Option<&str>) -> Result<PullRequestPage>;
pub async fn branch_pull_requests(&self, repository: &RepositoryName, branches: &[String]) -> Result<Vec<PullRequest>>;
pub async fn pull_request_details(&self, repository: &RepositoryName, number: u64) -> Result<PullRequestDetails>;
```

## Diffs

The diff comes from Git, not from GitHub, so it has highlighting and all diff options and no size limit from GitHub. Missing commits are fetched by id without creating refs or touching FETCH_HEAD:

```rust
pub fn fetch_commits(&self, remote: &str, commits: &[CommitId], credential: Option<&HttpsCredential>, progress: impl FnMut(Progress)) -> Result<()>;
```

## Refreshing

Loaded when the window opens, on the refresh button, when the branches change, and when the view or window comes back after two minutes. Selection and tab stay.

## Tests

- GitHub: queries, paging, missing authors and checks, errors inside a successful answer.
- Git: fetching commits by id leaves no refs.
- App: branch matching with forks, stacks, shared files.
- Window: a fake GitHub server with a stack of two pull requests.
