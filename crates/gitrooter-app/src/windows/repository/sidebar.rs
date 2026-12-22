use std::collections::{HashMap, HashSet};

use gitrooter_git::{Branch, Remote, Stash, Tag, WorkingStatus, Worktree};

use crate::windows::repository::branch_tree::{TreeNode, build_tree};
use crate::windows::repository::stashes::{stash_detail, stash_title};
use crate::windows::repository::tags::newest_first;

pub const VIEW_HISTORY: &str = "view:history";
pub const VIEW_CHANGES: &str = "view:changes";
pub const VIEW_WORKTREES: &str = "view:worktrees";
pub const VIEW_PULL_REQUESTS: &str = "view:pull-requests";

const SECTION_PREFIX: &str = "section:";
const FOLDER_PREFIX: &str = "folder:";
const BRANCH_PREFIX: &str = "branch:";
const REMOTE_PREFIX: &str = "remote:";
const REMOTE_BRANCH_PREFIX: &str = "remote-branch:";
const TAG_PREFIX: &str = "tag:";
const STASH_PREFIX: &str = "stash:";
const FILTER_ID: &str = "filter";
const LOADING: &str = "Loading…";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Section,
    View,
    Folder,
    Branch,
    Remote,
    RemoteBranch,
    Tag,
    Stash,
    Placeholder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarEntry {
    pub kind: EntryKind,
    pub id: String,
    pub text: String,
    pub detail: String,
    pub badge: String,
    pub depth: usize,
    pub expandable: bool,
    pub expanded: bool,
    pub current: bool,
    pub elsewhere: bool,
}

impl SidebarEntry {
    fn new(kind: EntryKind, id: String, text: impl Into<String>, depth: usize) -> SidebarEntry {
        SidebarEntry {
            kind,
            id,
            text: text.into(),
            detail: String::new(),
            badge: String::new(),
            depth,
            expandable: false,
            expanded: false,
            current: false,
            elsewhere: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTarget<'a> {
    Section(&'a str),
    View(&'a str),
    Folder(&'a str),
    Branch(&'a str),
    Remote(&'a str),
    RemoteBranch(&'a str),
    Tag(&'a str),
    Stash(usize),
}

type TargetKind<'a> = fn(&'a str) -> SidebarTarget<'a>;

pub fn parse_target<'a>(id: &'a str) -> Option<SidebarTarget<'a>> {
    if id.starts_with("view:") {
        return Some(SidebarTarget::View(id));
    }
    let prefixed: [(&str, TargetKind<'a>); 6] = [
        (SECTION_PREFIX, SidebarTarget::Section),
        (FOLDER_PREFIX, SidebarTarget::Folder),
        (BRANCH_PREFIX, SidebarTarget::Branch),
        (REMOTE_BRANCH_PREFIX, SidebarTarget::RemoteBranch),
        (REMOTE_PREFIX, SidebarTarget::Remote),
        (TAG_PREFIX, SidebarTarget::Tag),
    ];
    for (prefix, target) in prefixed {
        if let Some(rest) = id.strip_prefix(prefix) {
            return Some(target(rest));
        }
    }
    id.strip_prefix(STASH_PREFIX)?
        .parse()
        .ok()
        .map(SidebarTarget::Stash)
}

pub fn stash_id(index: usize) -> String {
    format!("{STASH_PREFIX}{index}")
}

pub fn tag_id(name: &str) -> String {
    format!("{TAG_PREFIX}{name}")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkspaceBadges {
    pub history: String,
    pub changes: String,
    pub worktrees: String,
    pub pull_requests: String,
}

pub fn workspace_badges(
    ahead: usize,
    status: Option<&WorkingStatus>,
    worktrees: Option<&[Worktree]>,
    pull_requests: usize,
) -> WorkspaceBadges {
    let count = |value: usize| {
        if value == 0 {
            String::new()
        } else {
            value.to_string()
        }
    };
    WorkspaceBadges {
        history: if ahead == 0 {
            String::new()
        } else {
            format!("↑{ahead}")
        },
        changes: count(status.map_or(0, |status| status.files.len())),
        worktrees: count(worktrees.map_or(0, <[Worktree]>::len)),
        pull_requests: count(pull_requests),
    }
}

pub fn ahead_behind_text(ahead: usize, behind: usize) -> String {
    let mut parts = Vec::new();
    if ahead > 0 {
        parts.push(format!("↑{ahead}"));
    }
    if behind > 0 {
        parts.push(format!("↓{behind}"));
    }
    parts.join(" ")
}

pub struct SidebarData<'a> {
    pub badges: &'a WorkspaceBadges,
    pub branches: Option<&'a [Branch]>,
    pub remotes: Option<&'a [Remote]>,
    pub tags: Option<&'a [Tag]>,
    pub stashes: Option<&'a [Stash]>,
    pub pull_requests: &'a HashMap<String, u64>,
    pub now: i64,
}

#[derive(Debug, Clone, Default)]
pub struct SidebarState {
    pub filter: String,
    toggled: HashSet<String>,
}

impl SidebarState {
    pub fn toggle(&mut self, id: &str) {
        if !self.toggled.remove(id) {
            self.toggled.insert(id.to_owned());
        }
    }

    fn is_expanded(&self, id: &str) -> bool {
        let default = !id.starts_with(REMOTE_PREFIX);
        default != self.toggled.contains(id)
    }
}

struct Builder<'a> {
    state: &'a SidebarState,
    filter: String,
    entries: Vec<SidebarEntry>,
    loading: bool,
}

impl Builder<'_> {
    fn filtering(&self) -> bool {
        !self.filter.is_empty()
    }

    fn matches(&self, text: &str) -> bool {
        !self.filtering() || text.to_lowercase().contains(&self.filter)
    }

    fn expanded(&self, id: &str) -> bool {
        self.filtering() || self.state.is_expanded(id)
    }

    fn branches_section(&mut self, data: &SidebarData<'_>) {
        let local = data
            .branches
            .map(|branches| local_branches(self, branches, data.pull_requests));
        let count = data
            .branches
            .map(|branches| branches.iter().filter(|branch| branch.is_local).count());
        self.section(
            "branches",
            "Branches",
            badge(count),
            EntryKind::Branch,
            local,
            "No branches",
        );
    }

    fn remotes_section(&mut self, data: &SidebarData<'_>) {
        let remotes = data
            .remotes
            .zip(data.branches)
            .map(|(remotes, branches)| remote_entries(self, remotes, branches));
        self.section(
            "remotes",
            "Remotes",
            badge(data.remotes.map(<[Remote]>::len)),
            EntryKind::Remote,
            remotes,
            "No remotes",
        );
    }

    fn tags_section(&mut self, data: &SidebarData<'_>) {
        let tags = data.tags.map(|tags| tag_entries(self, tags));
        self.section(
            "tags",
            "Tags",
            badge(data.tags.map(<[Tag]>::len)),
            EntryKind::Tag,
            tags,
            "No tags",
        );
    }

    fn stashes_section(&mut self, data: &SidebarData<'_>) {
        let stashes = data
            .stashes
            .map(|stashes| stash_entries(self, stashes, data.now));
        self.section(
            "stashes",
            "Stashes",
            badge(data.stashes.map(<[Stash]>::len)),
            EntryKind::Stash,
            stashes,
            "No stashes",
        );
    }

    fn section(
        &mut self,
        key: &str,
        title: &str,
        badge: String,
        counted: EntryKind,
        children: Option<Vec<SidebarEntry>>,
        empty: &str,
    ) {
        if self.filtering() && children.as_ref().is_none_or(Vec::is_empty) {
            self.loading |= children.is_none();
            return;
        }
        let id = format!("{SECTION_PREFIX}{key}");
        let expanded = self.expanded(&id);
        let mut header = SidebarEntry::new(EntryKind::Section, id.clone(), title, 0);
        header.badge = match &children {
            Some(children) if self.filtering() => children
                .iter()
                .filter(|child| child.kind == counted)
                .count()
                .to_string(),
            _ => badge,
        };
        header.expandable = true;
        header.expanded = expanded;
        self.entries.push(header);
        if !expanded {
            return;
        }
        match children {
            None => self.placeholder(&id, LOADING),
            Some(children) if children.is_empty() => self.placeholder(&id, empty),
            Some(children) => self.entries.extend(children),
        }
    }

    fn placeholder(&mut self, section: &str, text: &str) {
        self.entries.push(SidebarEntry::new(
            EntryKind::Placeholder,
            format!("{section}:placeholder"),
            text,
            1,
        ));
    }

    fn flatten<T>(
        &self,
        nodes: &[TreeNode<T>],
        scope: &str,
        depth: usize,
        out: &mut Vec<SidebarEntry>,
        leaf: &dyn Fn(&str, &T, usize) -> SidebarEntry,
    ) {
        for node in nodes {
            match node {
                TreeNode::Folder {
                    name,
                    path,
                    children,
                } => {
                    let id = format!("{FOLDER_PREFIX}{scope}:{path}");
                    let expanded = self.expanded(&id);
                    let mut folder = SidebarEntry::new(EntryKind::Folder, id, name, depth);
                    folder.expandable = true;
                    folder.expanded = expanded;
                    folder.badge = node.leaf_count().to_string();
                    out.push(folder);
                    if expanded {
                        self.flatten(children, scope, depth + 1, out, leaf);
                    }
                }
                TreeNode::Leaf { name, item, .. } => out.push(leaf(name, item, depth)),
            }
        }
    }
}

fn badge(count: Option<usize>) -> String {
    count.map(|count| count.to_string()).unwrap_or_default()
}

pub fn sidebar_entries(data: &SidebarData<'_>, state: &SidebarState) -> Vec<SidebarEntry> {
    let mut builder = Builder {
        state,
        filter: state.filter.trim().to_lowercase(),
        entries: Vec::new(),
        loading: false,
    };
    let views = workspace_views(data.badges);
    builder.entries.extend(workspace_section(state, views));
    let fixed = builder.entries.len();
    builder.branches_section(data);
    builder.remotes_section(data);
    builder.tags_section(data);
    builder.stashes_section(data);
    if builder.filtering() && builder.entries.len() == fixed {
        let text = if builder.loading {
            LOADING.to_owned()
        } else {
            format!("Nothing matches “{}”", state.filter.trim())
        };
        builder.placeholder(FILTER_ID, &text);
    }
    builder.entries
}

fn workspace_section(state: &SidebarState, views: Vec<SidebarEntry>) -> Vec<SidebarEntry> {
    let id = format!("{SECTION_PREFIX}workspace");
    let mut header = SidebarEntry::new(EntryKind::Section, id.clone(), "Workspace", 0);
    header.expandable = true;
    header.expanded = state.is_expanded(&id);
    let shown = if header.expanded { views } else { Vec::new() };
    std::iter::once(header).chain(shown).collect()
}

fn workspace_views(badges: &WorkspaceBadges) -> Vec<SidebarEntry> {
    [
        (VIEW_HISTORY, "History", &badges.history),
        (VIEW_CHANGES, "Changes", &badges.changes),
        (VIEW_WORKTREES, "Worktrees", &badges.worktrees),
        (VIEW_PULL_REQUESTS, "Pull requests", &badges.pull_requests),
    ]
    .into_iter()
    .map(|(id, title, badge)| {
        let mut entry = SidebarEntry::new(EntryKind::View, id.to_owned(), title, 1);
        entry.badge = badge.clone();
        entry
    })
    .collect()
}

fn local_branches(
    builder: &Builder<'_>,
    branches: &[Branch],
    pull_requests: &HashMap<String, u64>,
) -> Vec<SidebarEntry> {
    let tree = build_tree(
        branches
            .iter()
            .filter(|branch| branch.is_local && builder.matches(&branch.name))
            .map(|branch| (branch.name.clone(), branch)),
    );
    let mut entries = Vec::new();
    builder.flatten(
        &tree,
        "branches",
        1,
        &mut entries,
        &|name, branch, depth| {
            let mut entry = SidebarEntry::new(
                EntryKind::Branch,
                format!("{BRANCH_PREFIX}{}", branch.full_ref),
                name,
                depth,
            );
            entry.detail = branch_detail(branch, pull_requests.get(&branch.name));
            entry.current = branch.is_head;
            entry.elsewhere = !branch.is_head && branch.worktree_path.is_some();
            entry
        },
    );
    entries
}

fn branch_detail(branch: &Branch, pull_request: Option<&u64>) -> String {
    let position = ahead_behind_text(branch.ahead, branch.behind);
    match pull_request {
        Some(number) => format!("{position} #{number}").trim().to_owned(),
        None => position,
    }
}

pub fn owning_remote<'a>(remotes: &'a [Remote], branch: &str) -> Option<&'a Remote> {
    remotes
        .iter()
        .filter(|remote| {
            branch
                .strip_prefix(remote.name.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        })
        .max_by_key(|remote| remote.name.len())
}

fn remote_entries(
    builder: &Builder<'_>,
    remotes: &[Remote],
    branches: &[Branch],
) -> Vec<SidebarEntry> {
    let mut entries = Vec::new();
    for remote in remotes {
        let remote_matches = builder.matches(&remote.name);
        let owned: Vec<(String, &Branch)> = branches
            .iter()
            .filter(|branch| !branch.is_local)
            .filter(|branch| {
                owning_remote(remotes, &branch.name).is_some_and(|owner| owner.name == remote.name)
            })
            .filter(|branch| remote_matches || builder.matches(&branch.name))
            .map(|branch| {
                let short = branch.name[remote.name.len() + 1..].to_owned();
                (short, branch)
            })
            .collect();
        if builder.filtering() && !remote_matches && owned.is_empty() {
            continue;
        }
        let id = format!("{REMOTE_PREFIX}{}", remote.name);
        let expanded = builder.expanded(&id);
        let mut header = SidebarEntry::new(EntryKind::Remote, id, remote.name.clone(), 1);
        header.badge = owned.len().to_string();
        header.detail = remote.fetch_url.clone().unwrap_or_default();
        header.expandable = !owned.is_empty();
        header.expanded = expanded && header.expandable;
        let expand = header.expanded;
        entries.push(header);
        if !expand {
            continue;
        }
        let tree = build_tree(owned);
        let scope = format!("remotes:{}", remote.name);
        builder.flatten(&tree, &scope, 2, &mut entries, &|name, branch, depth| {
            SidebarEntry::new(
                EntryKind::RemoteBranch,
                format!("{REMOTE_BRANCH_PREFIX}{}", branch.full_ref),
                name,
                depth,
            )
        });
    }
    entries
}

fn tag_entries(builder: &Builder<'_>, tags: &[Tag]) -> Vec<SidebarEntry> {
    newest_first(tags.iter().filter(|tag| builder.matches(&tag.name)))
        .into_iter()
        .map(|tag| {
            let mut entry = SidebarEntry::new(EntryKind::Tag, tag_id(&tag.name), &tag.name, 1);
            entry.detail = tag.target.short().to_owned();
            entry
        })
        .collect()
}

fn stash_entries(builder: &Builder<'_>, stashes: &[Stash], now: i64) -> Vec<SidebarEntry> {
    stashes
        .iter()
        .filter(|stash| {
            builder.matches(&stash.message)
                || stash
                    .branch
                    .as_deref()
                    .is_some_and(|branch| builder.matches(branch))
        })
        .map(|stash| {
            let mut entry = SidebarEntry::new(
                EntryKind::Stash,
                stash_id(stash.index),
                stash_title(stash),
                1,
            );
            entry.detail = stash_detail(stash, now);
            entry
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gitrooter_git::{CommitId, FileState, FileStatus, Head, Timestamp, WorktreeState};

    use super::*;

    fn commit() -> CommitId {
        "0123456789abcdef0123456789abcdef01234567".parse().unwrap()
    }

    fn local(name: &str) -> Branch {
        Branch {
            name: name.to_owned(),
            full_ref: format!("refs/heads/{name}"),
            is_local: true,
            is_head: false,
            target: commit(),
            upstream: None,
            ahead: 0,
            behind: 0,
            worktree_path: None,
        }
    }

    fn remote_branch(name: &str) -> Branch {
        Branch {
            full_ref: format!("refs/remotes/{name}"),
            is_local: false,
            ..local(name)
        }
    }

    fn remote(name: &str) -> Remote {
        Remote {
            name: name.to_owned(),
            fetch_url: Some(format!("https://example.com/{name}.git")),
            push_url: None,
            has_own_push_url: false,
        }
    }

    fn tag(name: &str) -> Tag {
        Tag {
            name: name.to_owned(),
            target: commit(),
            is_annotated: false,
            message: None,
            time: None,
        }
    }

    fn stash(index: usize, message: &str) -> Stash {
        Stash {
            index,
            message: message.to_owned(),
            id: commit(),
            branch: Some("main".to_owned()),
            time: Timestamp {
                seconds: 0,
                offset_seconds: 0,
            },
        }
    }

    struct Fixture {
        badges: WorkspaceBadges,
        branches: Vec<Branch>,
        remotes: Vec<Remote>,
        tags: Vec<Tag>,
        stashes: Vec<Stash>,
        pull_requests: HashMap<String, u64>,
    }

    impl Fixture {
        fn new() -> Fixture {
            let mut main = local("main");
            main.is_head = true;
            main.ahead = 1;
            main.behind = 2;
            let mut agent = local("feat/agent");
            agent.worktree_path = Some(PathBuf::from("wt"));
            Fixture {
                badges: WorkspaceBadges::default(),
                branches: vec![
                    main,
                    agent,
                    local("feat/ui/sidebar"),
                    local("hotfix"),
                    remote_branch("origin/main"),
                    remote_branch("origin/feat/x"),
                    remote_branch("upstream/team/main"),
                    remote_branch("upstream/team/release/1.0"),
                ],
                remotes: vec![remote("origin"), remote("upstream/team")],
                tags: vec![tag("v1.1"), tag("v1.0")],
                pull_requests: HashMap::from([("hotfix".to_owned(), 12)]),
                stashes: vec![stash(0, "wip parser"), stash(1, "experiment")],
            }
        }

        fn data(&self) -> SidebarData<'_> {
            SidebarData {
                badges: &self.badges,
                branches: Some(&self.branches),
                remotes: Some(&self.remotes),
                tags: Some(&self.tags),
                stashes: Some(&self.stashes),
                pull_requests: &self.pull_requests,
                now: 3600,
            }
        }
    }

    fn outline(entries: &[SidebarEntry]) -> Vec<String> {
        entries
            .iter()
            .map(|entry| {
                let marker = if entry.expandable {
                    if entry.expanded { "v " } else { "> " }
                } else {
                    ""
                };
                format!("{}{marker}{}", "  ".repeat(entry.depth), entry.text)
            })
            .collect()
    }

    #[test]
    fn builds_every_section_with_trees() {
        let fixture = Fixture::new();
        let entries = sidebar_entries(&fixture.data(), &SidebarState::default());
        assert_eq!(
            outline(&entries),
            [
                "v Workspace",
                "  History",
                "  Changes",
                "  Worktrees",
                "  Pull requests",
                "v Branches",
                "  v feat",
                "    v ui",
                "      sidebar",
                "    agent",
                "  hotfix",
                "  main",
                "v Remotes",
                "  > origin",
                "  > upstream/team",
                "v Tags",
                "  v1.0",
                "  v1.1",
                "v Stashes",
                "  wip parser",
                "  experiment",
            ]
        );
    }

    #[test]
    fn branch_entries_carry_state() {
        let fixture = Fixture::new();
        let entries = sidebar_entries(&fixture.data(), &SidebarState::default());
        let main = entries.iter().find(|entry| entry.text == "main").unwrap();
        assert_eq!(main.id, "branch:refs/heads/main");
        assert!(main.current);
        assert_eq!(main.detail, "↑1 ↓2");
        let agent = entries.iter().find(|entry| entry.text == "agent").unwrap();
        assert!(agent.elsewhere);
        assert!(!agent.current);
        let hotfix = entries.iter().find(|entry| entry.text == "hotfix").unwrap();
        assert_eq!(hotfix.detail, "#12");
        let section = entries
            .iter()
            .find(|entry| entry.text == "Branches")
            .unwrap();
        assert_eq!(section.badge, "4");
        let folder = entries.iter().find(|entry| entry.text == "feat").unwrap();
        assert_eq!(folder.badge, "2");
        assert_eq!(folder.id, "folder:branches:feat");
    }

    #[test]
    fn remotes_expand_into_trees_of_their_own_branches() {
        let fixture = Fixture::new();
        let mut state = SidebarState::default();
        state.toggle("remote:origin");
        state.toggle("remote:upstream/team");
        let entries = sidebar_entries(&fixture.data(), &state);
        let remotes = &outline(&entries)[12..19];
        assert_eq!(
            remotes,
            [
                "v Remotes",
                "  v origin",
                "    v feat",
                "      x",
                "    main",
                "  v upstream/team",
                "    v release",
            ]
        );
        let upstream = entries
            .iter()
            .find(|entry| entry.text == "upstream/team")
            .unwrap();
        assert_eq!(upstream.badge, "2");
        let x = entries.iter().find(|entry| entry.text == "x").unwrap();
        assert_eq!(x.id, "remote-branch:refs/remotes/origin/feat/x");
    }

    #[test]
    fn collapsing_hides_children_and_toggling_twice_restores_them() {
        let fixture = Fixture::new();
        let mut state = SidebarState::default();
        state.toggle("section:branches");
        state.toggle("folder:branches:feat");
        let entries = sidebar_entries(&fixture.data(), &state);
        let text = outline(&entries);
        assert!(text.contains(&"> Branches".to_owned()));
        assert!(!text.iter().any(|line| line.contains("hotfix")));
        state.toggle("section:branches");
        let text = outline(&sidebar_entries(&fixture.data(), &state));
        assert!(text.contains(&"  > feat".to_owned()));
        assert!(!text.iter().any(|line| line.contains("sidebar")));
        assert!(text.iter().any(|line| line.contains("hotfix")));
    }

    #[test]
    fn filtering_keeps_matches_with_their_folders_expanded() {
        let fixture = Fixture::new();
        let mut state = SidebarState::default();
        state.toggle("folder:branches:feat");
        state.filter = "SIDE".to_owned();
        let entries = sidebar_entries(&fixture.data(), &state);
        assert_eq!(
            outline(&entries)[5..],
            ["v Branches", "  v feat", "    v ui", "      sidebar"]
        );
        assert_eq!(entries[5].badge, "1");
    }

    #[test]
    fn filtering_searches_every_section() {
        let fixture = Fixture::new();
        let state = SidebarState {
            filter: "e".to_owned(),
            ..SidebarState::default()
        };
        let text = outline(&sidebar_entries(&fixture.data(), &state));
        assert!(text.contains(&"  History".to_owned()));
        assert!(text.contains(&"  v upstream/team".to_owned()));
        assert!(text.contains(&"  experiment".to_owned()));
        assert!(!text.contains(&"v Tags".to_owned()));
        let state = SidebarState {
            filter: "release".to_owned(),
            ..SidebarState::default()
        };
        assert_eq!(
            outline(&sidebar_entries(&fixture.data(), &state))[5..],
            [
                "v Remotes",
                "  v upstream/team",
                "    v release",
                "      1.0"
            ]
        );
    }

    #[test]
    fn a_filter_without_matches_says_so() {
        let fixture = Fixture::new();
        let state = SidebarState {
            filter: "zzz".to_owned(),
            ..SidebarState::default()
        };
        let entries = sidebar_entries(&fixture.data(), &state);
        assert_eq!(outline(&entries)[5..], ["  Nothing matches “zzz”"]);
        assert_eq!(entries[5].kind, EntryKind::Placeholder);
    }

    #[test]
    fn loading_and_empty_sections_show_placeholders() {
        let badges = WorkspaceBadges::default();
        let data = SidebarData {
            badges: &badges,
            branches: None,
            remotes: Some(&[]),
            tags: None,
            stashes: Some(&[]),
            pull_requests: &HashMap::new(),
            now: 0,
        };
        let text = outline(&sidebar_entries(&data, &SidebarState::default()));
        assert_eq!(
            &text[5..],
            [
                "v Branches",
                "  Loading…",
                "v Remotes",
                "  Loading…",
                "v Tags",
                "  Loading…",
                "v Stashes",
                "  No stashes"
            ]
        );
        let state = SidebarState {
            filter: "x".to_owned(),
            ..SidebarState::default()
        };
        assert_eq!(
            outline(&sidebar_entries(&data, &state))[5..],
            ["  Loading…"]
        );
    }

    #[test]
    fn stashes_show_branch_and_age_and_tags_sort_newest_first() {
        let mut fixture = Fixture::new();
        fixture.tags[1].time = Some(Timestamp {
            seconds: 50,
            offset_seconds: 0,
        });
        fixture.tags.push(tag("v2.0"));
        fixture.tags[2].time = Some(Timestamp {
            seconds: 90,
            offset_seconds: 0,
        });
        let entries = sidebar_entries(&fixture.data(), &SidebarState::default());
        let text = outline(&entries);
        let tags = text.iter().position(|line| line == "v Tags").unwrap();
        assert_eq!(&text[tags + 1..tags + 4], ["  v2.0", "  v1.0", "  v1.1"]);
        let stash = entries
            .iter()
            .find(|entry| entry.id == stash_id(1))
            .unwrap();
        assert_eq!(stash.text, "experiment");
        assert_eq!(stash.detail, "main · 1h");
        assert_eq!(tag_id("v2.0"), "tag:v2.0");
        let state = SidebarState {
            filter: "MAIN".to_owned(),
            ..SidebarState::default()
        };
        let text = outline(&sidebar_entries(&fixture.data(), &state));
        assert!(text.contains(&"  wip parser".to_owned()));
    }

    #[test]
    fn targets_round_trip_from_ids() {
        assert_eq!(
            parse_target("branch:refs/heads/feat/x"),
            Some(SidebarTarget::Branch("refs/heads/feat/x"))
        );
        assert_eq!(
            parse_target("remote-branch:refs/remotes/origin/main"),
            Some(SidebarTarget::RemoteBranch("refs/remotes/origin/main"))
        );
        assert_eq!(
            parse_target("remote:origin"),
            Some(SidebarTarget::Remote("origin"))
        );
        assert_eq!(parse_target("stash:3"), Some(SidebarTarget::Stash(3)));
        assert_eq!(
            parse_target(VIEW_CHANGES),
            Some(SidebarTarget::View(VIEW_CHANGES))
        );
        assert_eq!(parse_target("tag:v1"), Some(SidebarTarget::Tag("v1")));
        assert_eq!(parse_target("stash:x"), None);
        assert_eq!(parse_target("unknown"), None);
    }

    fn file(path: &str) -> FileStatus {
        FileStatus {
            path: path.to_owned(),
            original_path: None,
            index: FileState::Modified,
            work_tree: FileState::Unmodified,
            is_conflicted: false,
        }
    }

    fn worktree(path: &str) -> Worktree {
        Worktree {
            path: PathBuf::from(path),
            is_main: false,
            is_current: false,
            head: Some(Head::Branch("main".to_owned())),
            problem: None,
            head_commit: None,
            is_bare: false,
            is_locked: false,
            lock_reason: None,
            is_prunable: false,
            prunable_reason: None,
            state: WorktreeState::Ok,
            last_modified: None,
        }
    }

    #[test]
    fn workspace_badges_count_unpushed_commits_changes_and_worktrees() {
        let status = WorkingStatus {
            files: vec![file("a"), file("b"), file("c")],
            ..WorkingStatus::default()
        };
        let worktrees = [worktree("a"), worktree("b")];
        assert_eq!(
            workspace_badges(2, Some(&status), Some(&worktrees), 4),
            WorkspaceBadges {
                history: "↑2".to_owned(),
                changes: "3".to_owned(),
                worktrees: "2".to_owned(),
                pull_requests: "4".to_owned(),
            }
        );
        assert_eq!(
            workspace_badges(0, Some(&WorkingStatus::default()), None, 0),
            WorkspaceBadges::default()
        );
    }

    #[test]
    fn ahead_behind_text_skips_zero_counts() {
        assert_eq!(ahead_behind_text(0, 0), "");
        assert_eq!(ahead_behind_text(3, 0), "↑3");
        assert_eq!(ahead_behind_text(0, 4), "↓4");
        assert_eq!(ahead_behind_text(1, 2), "↑1 ↓2");
    }
}
