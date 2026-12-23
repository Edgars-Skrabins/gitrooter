use std::collections::{HashMap, HashSet};

use gitrooter_git::{Branch, Remote, Tag};

use crate::windows::repository::branch_tree::{TreeNode, build_tree};
use crate::windows::repository::tags::newest_first;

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
    Folder,
    Branch,
    Remote,
    RemoteBranch,
    Tag,
    Placeholder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefEntry {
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

impl RefEntry {
    fn new(kind: EntryKind, id: String, text: impl Into<String>, depth: usize) -> RefEntry {
        RefEntry {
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
pub enum RefTarget<'a> {
    Section(&'a str),
    Folder(&'a str),
    Branch(&'a str),
    Remote(&'a str),
    RemoteBranch(&'a str),
    Tag(&'a str),
    Stash(usize),
}

type TargetKind<'a> = fn(&'a str) -> RefTarget<'a>;

pub fn parse_target<'a>(id: &'a str) -> Option<RefTarget<'a>> {
    let prefixed: [(&str, TargetKind<'a>); 6] = [
        (SECTION_PREFIX, RefTarget::Section),
        (FOLDER_PREFIX, RefTarget::Folder),
        (BRANCH_PREFIX, RefTarget::Branch),
        (REMOTE_BRANCH_PREFIX, RefTarget::RemoteBranch),
        (REMOTE_PREFIX, RefTarget::Remote),
        (TAG_PREFIX, RefTarget::Tag),
    ];
    for (prefix, target) in prefixed {
        if let Some(rest) = id.strip_prefix(prefix) {
            return Some(target(rest));
        }
    }
    id.strip_prefix(STASH_PREFIX)?
        .parse()
        .ok()
        .map(RefTarget::Stash)
}

pub fn stash_id(index: usize) -> String {
    format!("{STASH_PREFIX}{index}")
}

pub fn branch_id(full_ref: &str) -> String {
    format!("{BRANCH_PREFIX}{full_ref}")
}

pub fn tag_id(name: &str) -> String {
    format!("{TAG_PREFIX}{name}")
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

pub struct RefTreeData<'a> {
    pub branches: Option<&'a [Branch]>,
    pub remotes: Option<&'a [Remote]>,
    pub tags: Option<&'a [Tag]>,
    pub pull_requests: &'a HashMap<String, u64>,
}

#[derive(Debug, Clone, Default)]
pub struct RefTreeState {
    pub filter: String,
    toggled: HashSet<String>,
}

impl RefTreeState {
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
    state: &'a RefTreeState,
    filter: String,
    entries: Vec<RefEntry>,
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

    fn branches_section(&mut self, data: &RefTreeData<'_>) {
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

    fn remotes_section(&mut self, data: &RefTreeData<'_>) {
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

    fn tags_section(&mut self, data: &RefTreeData<'_>) {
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

    fn section(
        &mut self,
        key: &str,
        title: &str,
        badge: String,
        counted: EntryKind,
        children: Option<Vec<RefEntry>>,
        empty: &str,
    ) {
        if self.filtering() && children.as_ref().is_none_or(Vec::is_empty) {
            self.loading |= children.is_none();
            return;
        }
        let id = format!("{SECTION_PREFIX}{key}");
        let expanded = self.expanded(&id);
        let mut header = RefEntry::new(EntryKind::Section, id.clone(), title, 0);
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
        self.entries.push(RefEntry::new(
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
        out: &mut Vec<RefEntry>,
        leaf: &dyn Fn(&str, &T, usize) -> RefEntry,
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
                    let mut folder = RefEntry::new(EntryKind::Folder, id, name, depth);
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

pub fn ref_entries(data: &RefTreeData<'_>, state: &RefTreeState) -> Vec<RefEntry> {
    let mut builder = Builder {
        state,
        filter: state.filter.trim().to_lowercase(),
        entries: Vec::new(),
        loading: false,
    };
    builder.branches_section(data);
    builder.remotes_section(data);
    builder.tags_section(data);
    if builder.filtering() && builder.entries.is_empty() {
        let text = if builder.loading {
            LOADING.to_owned()
        } else {
            format!("Nothing matches “{}”", state.filter.trim())
        };
        builder.placeholder(FILTER_ID, &text);
    }
    builder.entries
}

fn local_branches(
    builder: &Builder<'_>,
    branches: &[Branch],
    pull_requests: &HashMap<String, u64>,
) -> Vec<RefEntry> {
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
            let mut entry =
                RefEntry::new(EntryKind::Branch, branch_id(&branch.full_ref), name, depth);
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

fn remote_entries(builder: &Builder<'_>, remotes: &[Remote], branches: &[Branch]) -> Vec<RefEntry> {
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
        let mut header = RefEntry::new(EntryKind::Remote, id, remote.name.clone(), 1);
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
            RefEntry::new(
                EntryKind::RemoteBranch,
                format!("{REMOTE_BRANCH_PREFIX}{}", branch.full_ref),
                name,
                depth,
            )
        });
    }
    entries
}

fn tag_entries(builder: &Builder<'_>, tags: &[Tag]) -> Vec<RefEntry> {
    newest_first(tags.iter().filter(|tag| builder.matches(&tag.name)))
        .into_iter()
        .map(|tag| {
            let mut entry = RefEntry::new(EntryKind::Tag, tag_id(&tag.name), &tag.name, 1);
            entry.detail = tag.target.short().to_owned();
            entry
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gitrooter_git::{CommitId, Timestamp};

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
            committed_at: 0,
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

    struct Fixture {
        branches: Vec<Branch>,
        remotes: Vec<Remote>,
        tags: Vec<Tag>,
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
                branches: vec![
                    main,
                    agent,
                    local("feat/ui/panel"),
                    local("hotfix"),
                    remote_branch("origin/main"),
                    remote_branch("origin/feat/x"),
                    remote_branch("upstream/team/main"),
                    remote_branch("upstream/team/release/1.0"),
                ],
                remotes: vec![remote("origin"), remote("upstream/team")],
                tags: vec![tag("v1.1"), tag("v1.0")],
                pull_requests: HashMap::from([("hotfix".to_owned(), 12)]),
            }
        }

        fn data(&self) -> RefTreeData<'_> {
            RefTreeData {
                branches: Some(&self.branches),
                remotes: Some(&self.remotes),
                tags: Some(&self.tags),
                pull_requests: &self.pull_requests,
            }
        }
    }

    fn outline(entries: &[RefEntry]) -> Vec<String> {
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
        let entries = ref_entries(&fixture.data(), &RefTreeState::default());
        assert_eq!(
            outline(&entries),
            [
                "v Branches",
                "  v feat",
                "    v ui",
                "      panel",
                "    agent",
                "  hotfix",
                "  main",
                "v Remotes",
                "  > origin",
                "  > upstream/team",
                "v Tags",
                "  v1.0",
                "  v1.1",
            ]
        );
    }

    #[test]
    fn branch_entries_carry_state() {
        let fixture = Fixture::new();
        let entries = ref_entries(&fixture.data(), &RefTreeState::default());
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
        let mut state = RefTreeState::default();
        state.toggle("remote:origin");
        state.toggle("remote:upstream/team");
        let entries = ref_entries(&fixture.data(), &state);
        let remotes = &outline(&entries)[7..14];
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
        let mut state = RefTreeState::default();
        state.toggle("section:branches");
        state.toggle("folder:branches:feat");
        let entries = ref_entries(&fixture.data(), &state);
        let text = outline(&entries);
        assert!(text.contains(&"> Branches".to_owned()));
        assert!(!text.iter().any(|line| line.contains("hotfix")));
        state.toggle("section:branches");
        let text = outline(&ref_entries(&fixture.data(), &state));
        assert!(text.contains(&"  > feat".to_owned()));
        assert!(!text.iter().any(|line| line.contains("panel")));
        assert!(text.iter().any(|line| line.contains("hotfix")));
    }

    #[test]
    fn filtering_keeps_matches_with_their_folders_expanded() {
        let fixture = Fixture::new();
        let mut state = RefTreeState::default();
        state.toggle("folder:branches:feat");
        state.filter = "PANE".to_owned();
        let entries = ref_entries(&fixture.data(), &state);
        assert_eq!(
            outline(&entries),
            ["v Branches", "  v feat", "    v ui", "      panel"]
        );
        assert_eq!(entries[0].badge, "1");
    }

    #[test]
    fn filtering_searches_every_section() {
        let fixture = Fixture::new();
        let state = RefTreeState {
            filter: "e".to_owned(),
            ..RefTreeState::default()
        };
        let text = outline(&ref_entries(&fixture.data(), &state));
        assert!(text.contains(&"  v upstream/team".to_owned()));
        assert!(!text.contains(&"v Tags".to_owned()));
        let state = RefTreeState {
            filter: "release".to_owned(),
            ..RefTreeState::default()
        };
        assert_eq!(
            outline(&ref_entries(&fixture.data(), &state)),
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
        let state = RefTreeState {
            filter: "zzz".to_owned(),
            ..RefTreeState::default()
        };
        let entries = ref_entries(&fixture.data(), &state);
        assert_eq!(outline(&entries), ["  Nothing matches “zzz”"]);
        assert_eq!(entries[0].kind, EntryKind::Placeholder);
    }

    #[test]
    fn loading_and_empty_sections_show_placeholders() {
        let data = RefTreeData {
            branches: None,
            remotes: Some(&[]),
            tags: None,
            pull_requests: &HashMap::new(),
        };
        let text = outline(&ref_entries(&data, &RefTreeState::default()));
        assert_eq!(
            text,
            [
                "v Branches",
                "  Loading…",
                "v Remotes",
                "  Loading…",
                "v Tags",
                "  Loading…"
            ]
        );
        let state = RefTreeState {
            filter: "x".to_owned(),
            ..RefTreeState::default()
        };
        assert_eq!(outline(&ref_entries(&data, &state)), ["  Loading…"]);
    }

    #[test]
    fn tags_sort_newest_first() {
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
        let entries = ref_entries(&fixture.data(), &RefTreeState::default());
        let text = outline(&entries);
        let tags = text.iter().position(|line| line == "v Tags").unwrap();
        assert_eq!(&text[tags + 1..tags + 4], ["  v2.0", "  v1.0", "  v1.1"]);
        assert_eq!(tag_id("v2.0"), "tag:v2.0");
    }

    #[test]
    fn targets_round_trip_from_ids() {
        assert_eq!(
            parse_target("branch:refs/heads/feat/x"),
            Some(RefTarget::Branch("refs/heads/feat/x"))
        );
        assert_eq!(
            parse_target("remote-branch:refs/remotes/origin/main"),
            Some(RefTarget::RemoteBranch("refs/remotes/origin/main"))
        );
        assert_eq!(
            parse_target("remote:origin"),
            Some(RefTarget::Remote("origin"))
        );
        assert_eq!(parse_target("stash:3"), Some(RefTarget::Stash(3)));
        assert_eq!(parse_target("tag:v1"), Some(RefTarget::Tag("v1")));
        assert_eq!(parse_target("stash:x"), None);
        assert_eq!(parse_target("unknown"), None);
    }

    #[test]
    fn ahead_behind_text_skips_zero_counts() {
        assert_eq!(ahead_behind_text(0, 0), "");
        assert_eq!(ahead_behind_text(3, 0), "↑3");
        assert_eq!(ahead_behind_text(0, 4), "↓4");
        assert_eq!(ahead_behind_text(1, 2), "↑1 ↓2");
    }
}
