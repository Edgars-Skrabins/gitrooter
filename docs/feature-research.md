# Git GUI Feature Research: Sourcetree & GitKraken

Importance scale (for building a Git GUI client):
- **Must have**: a Git GUI isn't usable or competitive without it
- **High**: expected by most users
- **Medium**: valued by a good share of users
- **Low**: niche, nice to have, or vendor-specific

---

## Core features (both tools have these)

| Feature | Description | Importance |
|---|---|---|
| Clone / init / open repos | Clone from a URL or hosting account, create a new repo, or open an existing local one | Must have |
| Commit graph / history view | Visual graph of commits, branches and merges, with author, date and message | Must have |
| Staging area | Stage or unstage whole files, single hunks, or single lines before committing | Must have |
| Commit | Write a message and commit; amend the last commit | Must have |
| Diff viewer | Side-by-side or inline diff for working-copy changes and any commit | Must have |
| Branch management | Create, checkout, rename, delete local and remote branches | Must have |
| Push / pull / fetch | Sync with remotes, including force push (with protection) and auto-fetch | Must have |
| Merge | Merge branches through the UI, by drag-and-drop or menu | Must have |
| Merge conflict resolution | Show conflicted files, pick ours/theirs, or open a merge tool | Must have |
| Remote management | Add, edit and remove remotes | Must have |
| Rebase | Rebase a branch onto another | High |
| Interactive rebase | Reorder, squash, reword, edit or drop commits visually | High |
| Stash | Stash changes, apply, pop, drop, and stash specific files | High |
| Tags | Create, push and delete lightweight and annotated tags | High |
| Cherry-pick | Apply a single commit from another branch | High |
| Revert / reset | Revert a commit; reset soft, mixed or hard to a commit | High |
| File history and blame | See how a file changed over time and who changed each line | High |
| Search commits | Find by message, author, SHA or file | High |
| Discard changes | Throw away working-copy changes per file or hunk | High |
| SSH key / credential management | Generate or load SSH keys, store HTTPS credentials and tokens | High |
| Hosting integrations | Connect GitHub, GitLab, Bitbucket and Azure DevOps accounts to browse and clone repos | High |
| Git LFS | Track, pull and push large files through Git LFS | Medium |
| Submodules | Add, update and open submodules | Medium |
| Git-flow | Built-in support for the feature / release / hotfix branching model | Medium |
| .gitignore management | Ignore a file or pattern from the UI | Medium |
| External diff / merge tools | Use Beyond Compare, KDiff3, VS Code and similar tools | Medium |
| Commit signing (GPG) | Sign commits with GPG keys | Medium |
| Multiple repo tabs | Keep several repos open at once in tabs | Medium |
| Hooks support | Respect the repo's Git hooks (pre-commit and others) | Medium |
| Embedded terminal | Open a terminal in the repo from inside the app | Medium |
| Undo / redo | Undo the last Git action | Medium (GitKraken only, see below) |
| Dark / light themes | Change the UI's colors | Low |

---

## Sourcetree-specific features

Sourcetree is free, from Atlassian, Windows and macOS only.

| Feature | Description | Importance |
|---|---|---|
| Free for all use | No paid tier, commercial use included | High |
| Bundled or system Git | Choose embedded Git or the system install | Medium |
| Mercurial support | Also manages Mercurial (hg) repositories | Low |
| Deep Bitbucket / Jira integration | Bitbucket account linking; Jira issue keys linked in commit messages | Medium |
| Custom actions | Define your own commands or scripts and run them from menus | Medium |
| Pull requests | Create pull requests on the hosting site from the app | Medium |
| Repository browser / bookmarks | Sidebar list of local repos with grouping and folders | Medium |
| Line-ending and whitespace options | Control CRLF handling and whitespace in diffs | Low |
| Git LFS manager | Initialize LFS, track or untrack patterns, prune LFS content | Medium |
| git-flow AVH | Ships the git-flow extension and walks you through starting and finishing branches | Medium |
| Detailed command output | Shows the raw Git commands it runs, for learning and debugging | Medium |

**Known weaknesses:** no Linux build; slow on large repos; no undo button; limited AI or team features.

---

## GitKraken-specific features

GitKraken Desktop is free for public repos; Pro and team plans for private and enterprise repos. Windows, macOS and Linux.

| Feature | Description | Importance |
|---|---|---|
| Cross-platform (incl. Linux, ARM) | Same app on Windows, macOS and Linux, with ARM builds | High |
| Undo / redo button | One-click undo of checkout, commit, discard, branch delete and more | High |
| Drag-and-drop graph actions | Drag a branch onto another to merge, rebase or push | High |
| Built-in merge conflict editor | Three-way merge tool inside the app, with an output editor | High |
| Built-in code editor | Edit files directly in the app, with syntax highlighting | Medium |
| Pull request management | Create, view, review, comment on and merge PRs for GitHub, GitLab, Bitbucket and Azure | High |
| Launchpad | One dashboard of PRs, issues and WIP across all repos and services | Medium |
| Workspaces | Group many repos together to clone, fetch or work on them as a set | Medium |
| Issue tracker integrations | Jira, GitHub Issues, GitLab, Trello and Azure Boards; create a branch from an issue | Medium |
| Profiles | Switch between identities (work and personal), each with its own accounts and settings | Medium |
| Worktrees | Create and manage Git worktrees from the UI | Medium |
| Sparse checkout | Check out only part of a large repo | Low |
| Pin branch in graph | Keep a chosen branch fixed at the left of the graph | Low |
| Hide / solo branches | Filter the graph to show only some branches | Medium |
| Commit graph minimap and filtering | Fast navigation and filtering in large histories | Medium |
| Team view / conflict prevention | Warns when teammates edit the same files on other branches, before a conflict happens | Medium |
| Cloud Patches | Share uncommitted changes as a link for early review | Low |
| Code Suggest | Suggest changes on any file in a PR, beyond the diffed lines | Low |
| GitKraken AI | Writes commit messages, explains commits, summarizes stashes and PRs, helps resolve conflicts; can use OpenAI, Anthropic and Gemini models | Medium |
| Agent sessions view | Start and monitor parallel AI coding-agent sessions in one panel | Low |
| Stacked PR rebase | Rebase a stack of GitHub PRs in one action | Low |
| Fuzzy finder / command palette | Keyboard-driven way to run any action | High |
| Multi-commit actions | Select several commits to cherry-pick, revert or squash together | Medium |
| GitKraken CLI and GitLens link | Companion terminal tool and VS Code extension sharing the same account | Low |
| Self-hosted / enterprise | Works with GitHub Enterprise, GitLab self-managed and Bitbucket Server, plus SSO | Medium |

**Known weaknesses:** Electron app with heavy memory use; private-repo features need a paid plan; requires an account login.

---

## Takeaways for GitRooter

1. **Baseline (must have):** clone/open, graph, hunk/line staging, commit/amend, diff, branches, push/pull/fetch, merge, conflict resolution.
2. **Gaps you could fill:** Sourcetree has no Linux build and no undo; GitKraken is paid, heavy, and needs an account. A fast, free, cross-platform client with undo, a good graph, and a built-in conflict editor would cover the main complaints about both.
3. **Leave for later:** AI features, team presence, cloud patches, agent sessions, Mercurial.

Sources:
- https://www.atlassian.com/software/sourcetree
- https://www.atlassian.com/blog/sourcetree/smart-branching-with-sourcetree-and-git-flow
- https://www.atlassian.com/blog/sourcetree/interactive-rebase-sourcetree
- https://kapeli.com/cheat_sheets/Sourcetree.docset/Contents/Resources/Documents/index
- https://www.gitkraken.com/compare/gitkraken-vs-sourcetree
- https://help.gitkraken.com/gitkraken-desktop/11x/
- https://www.componentsource.com/product/gitkraken/releases/2951151
- https://www.componentsource.com/product/gitkraken/releases/2959401
- https://www.componentsource.com/product/gitkraken/releases/2962616
- https://www.componentsource.com/product/gitkraken/releases/2972501
