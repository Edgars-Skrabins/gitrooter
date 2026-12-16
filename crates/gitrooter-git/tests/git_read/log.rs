use gitrooter_git::{EdgeKind, Error, GraphEdge, GraphRow, LogQuery, RefKind, Repository};

use crate::support::TestRepo;

struct MergeTopology {
    repo: TestRepo,
    c1: String,
    f1: String,
    c2: String,
    f2: String,
    merge: String,
}

fn merge_topology() -> MergeTopology {
    let repo = TestRepo::new();
    let c1 = repo.commit_file("main.txt", "1\n", "c1");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    let f1 = repo.commit_file("feature.txt", "1\n", "f1");
    repo.git(&["checkout", "-q", "main"]);
    let c2 = repo.commit_file("main.txt", "2\n", "c2");
    repo.git(&["checkout", "-q", "feature"]);
    let f2 = repo.commit_file("feature.txt", "2\n", "f2");
    repo.git(&["checkout", "-q", "main"]);
    repo.git(&["merge", "-q", "--no-ff", "-m", "merge feature", "feature"]);
    let merge = repo.head();
    MergeTopology {
        repo,
        c1,
        f1,
        c2,
        f2,
        merge,
    }
}

fn edge(from_column: usize, to_column: usize, colour: usize, kind: EdgeKind) -> GraphEdge {
    GraphEdge {
        from_column,
        to_column,
        colour,
        kind,
    }
}

fn ids(rows: &[GraphRow]) -> Vec<&str> {
    rows.iter().map(|row| row.commit.id.as_str()).collect()
}

#[test]
fn walks_linear_history_newest_first() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "1\n", "first");
    let second = repo.commit_file("a.txt", "2\n", "second\n\nbody");
    let third = repo.commit_file("a.txt", "3\n", "third");
    let page = repo.open().log(&LogQuery::default()).unwrap();
    assert!(!page.has_more);
    assert_eq!(ids(&page.rows), vec![&third, &second, &first]);
    let row = &page.rows[1];
    assert_eq!(row.commit.subject, "second");
    assert_eq!(row.commit.short_id, &second[..7]);
    assert_eq!(row.commit.parents.len(), 1);
    assert_eq!(row.commit.parents[0].as_str(), first);
    assert_eq!(row.commit.author_name, "Test User");
    assert_eq!(row.commit.author_email, "test@example.com");
    assert!(row.commit.author_time.seconds > page.rows[2].commit.author_time.seconds);
    assert!(
        page.rows
            .iter()
            .all(|row| row.column == 0 && row.colour == 0)
    );
    assert_eq!(page.rows[0].edges, vec![edge(0, 0, 0, EdgeKind::Straight)]);
    assert!(page.rows[2].edges.is_empty());
}

#[test]
fn lays_out_lanes_for_a_merge_topology() {
    let topology = merge_topology();
    let page = topology.repo.open().log(&LogQuery::default()).unwrap();
    assert_eq!(
        ids(&page.rows),
        vec![
            &topology.merge,
            &topology.f2,
            &topology.c2,
            &topology.f1,
            &topology.c1
        ]
    );
    let placements: Vec<(usize, usize)> = page
        .rows
        .iter()
        .map(|row| (row.column, row.colour))
        .collect();
    assert_eq!(placements, vec![(0, 0), (1, 1), (0, 0), (1, 1), (0, 0)]);
    let straight = |column, colour| edge(column, column, colour, EdgeKind::Straight);
    assert_eq!(
        page.rows[0].edges,
        vec![straight(0, 0), edge(0, 1, 1, EdgeKind::MergeIn)]
    );
    assert_eq!(page.rows[1].edges, vec![straight(0, 0), straight(1, 1)]);
    assert_eq!(page.rows[2].edges, vec![straight(0, 0), straight(1, 1)]);
    assert_eq!(
        page.rows[3].edges,
        vec![straight(0, 0), edge(1, 0, 1, EdgeKind::BranchOut)]
    );
    assert!(page.rows[4].edges.is_empty());
    assert_eq!(page.rows[0].commit.parents.len(), 2);
}

#[test]
fn keeps_lanes_stable_between_pages() {
    let topology = merge_topology();
    let repo = topology.repo.open();
    let full = repo.log(&LogQuery::default()).unwrap();
    let mut paged = Vec::new();
    let mut skip = 0;
    loop {
        let page = repo
            .log(&LogQuery {
                skip,
                limit: 2,
                ..LogQuery::default()
            })
            .unwrap();
        skip += page.rows.len();
        paged.extend(page.rows);
        if !page.has_more {
            break;
        }
    }
    assert_eq!(paged, full.rows);
}

#[test]
fn reports_more_pages() {
    let topology = merge_topology();
    let repo = topology.repo.open();
    let first = repo
        .log(&LogQuery {
            limit: 3,
            ..LogQuery::default()
        })
        .unwrap();
    assert_eq!(first.rows.len(), 3);
    assert!(first.has_more);
    let last = repo
        .log(&LogQuery {
            skip: 3,
            limit: 3,
            ..LogQuery::default()
        })
        .unwrap();
    assert_eq!(last.rows.len(), 2);
    assert!(!last.has_more);
}

#[test]
fn labels_rows_with_refs() {
    let topology = merge_topology();
    topology.repo.git(&["tag", "v1", &topology.c1]);
    let page = topology.repo.open().log(&LogQuery::default()).unwrap();
    let main = &page.rows[0].refs;
    assert_eq!(main.len(), 1);
    assert_eq!(main[0].name, "main");
    assert_eq!(main[0].kind, RefKind::LocalBranch);
    assert!(main[0].is_head);
    let feature = &page.rows[1].refs;
    assert_eq!(feature[0].name, "feature");
    assert!(!feature[0].is_head);
    let tag = &page.rows[4].refs;
    assert_eq!(tag[0].name, "v1");
    assert_eq!(tag[0].kind, RefKind::Tag);
}

#[test]
fn labels_a_detached_head() {
    let topology = merge_topology();
    topology
        .repo
        .git(&["checkout", "-q", "--detach", &topology.c2]);
    let page = topology.repo.open().log(&LogQuery::default()).unwrap();
    let row = page
        .rows
        .iter()
        .find(|row| row.commit.id.as_str() == topology.c2)
        .unwrap();
    assert_eq!(row.refs.len(), 1);
    assert_eq!(row.refs[0].kind, RefKind::Head);
    assert_eq!(row.refs[0].name, "HEAD");
}

#[test]
fn includes_commits_reachable_only_from_other_refs() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "1\n", "base");
    repo.git(&["checkout", "-q", "-b", "side"]);
    let side = repo.commit_file("b.txt", "1\n", "side");
    repo.git(&["checkout", "-q", "main"]);
    repo.git(&["tag", "-a", "v1", "-m", "tag"]);
    let page = repo.open().log(&LogQuery::default()).unwrap();
    assert_eq!(page.rows.len(), 2);
    assert_eq!(page.rows[0].commit.id.as_str(), side);
}

#[test]
fn starts_from_the_requested_refs() {
    let topology = merge_topology();
    let page = topology
        .repo
        .open()
        .log(&LogQuery {
            start: vec!["feature".to_owned()],
            ..LogQuery::default()
        })
        .unwrap();
    assert_eq!(
        ids(&page.rows),
        vec![&topology.f2, &topology.f1, &topology.c1]
    );
}

#[test]
fn rejects_unknown_start_refs() {
    let topology = merge_topology();
    let result = topology.repo.open().log(&LogQuery {
        start: vec!["does-not-exist".to_owned()],
        ..LogQuery::default()
    });
    assert!(matches!(result, Err(Error::InvalidRevision { .. })));
}

#[test]
fn filters_by_path() {
    let topology = merge_topology();
    let page = topology
        .repo
        .open()
        .log(&LogQuery {
            path: Some("feature.txt".to_owned()),
            ..LogQuery::default()
        })
        .unwrap();
    assert_eq!(ids(&page.rows), vec![&topology.f2, &topology.f1]);
    assert!(page.rows.iter().all(|row| row.column == 0));
    assert_eq!(page.rows[0].edges, vec![edge(0, 0, 0, EdgeKind::Straight)]);
    assert!(page.rows[1].edges.is_empty());
}

#[test]
fn searches_messages_authors_and_ids() {
    let topology = merge_topology();
    let repo = topology.repo.open();
    let search = |text: &str| {
        repo.log(&LogQuery {
            search: Some(text.to_owned()),
            ..LogQuery::default()
        })
        .unwrap()
        .rows
        .into_iter()
        .map(|row| row.commit.id.to_string())
        .collect::<Vec<_>>()
    };
    assert_eq!(search("MERGE FEAT"), vec![topology.merge.clone()]);
    assert_eq!(search(&topology.c2[..8]), vec![topology.c2.clone()]);
    assert_eq!(search("test@example.com").len(), 5);
    assert!(search("nothing matches this").is_empty());
}

#[test]
fn returns_an_empty_page_for_an_unborn_branch() {
    let repo = TestRepo::new();
    let page = repo.open().log(&LogQuery::default()).unwrap();
    assert!(page.rows.is_empty());
    assert!(!page.has_more);
}

#[test]
fn walks_history_from_a_linked_worktree() {
    let topology = merge_topology();
    let worktree = topology.repo.add_worktree("linked", &["-b", "agent"]);
    let from_linked = Repository::open(&worktree)
        .unwrap()
        .log(&LogQuery::default())
        .unwrap();
    let from_main = topology.repo.open().log(&LogQuery::default()).unwrap();
    assert_eq!(ids(&from_linked.rows), ids(&from_main.rows));
    let agent = from_linked.rows[0]
        .refs
        .iter()
        .find(|label| label.name == "agent")
        .unwrap();
    assert!(agent.is_head);
}

#[test]
fn lays_out_the_same_lanes_with_a_commit_graph() {
    let topology = merge_topology();
    let without_graph = topology.repo.open().log(&LogQuery::default()).unwrap();
    topology.repo.git(&["commit-graph", "write", "--reachable"]);
    let with_graph = topology.repo.open().log(&LogQuery::default()).unwrap();
    assert_eq!(with_graph, without_graph);
}

#[test]
fn draws_every_parent_below_its_child_despite_clock_skew() {
    let repo = TestRepo::new();
    repo.set_clock(1_700_000_000);
    let base = repo.commit_file("a.txt", "1\n", "base");
    repo.set_clock(1_700_100_000);
    let parent = repo.commit_file("a.txt", "2\n", "parent");
    repo.git(&["branch", "side"]);
    repo.set_clock(1_700_050_000);
    let skewed = repo.commit_file("a.txt", "3\n", "skewed child");
    repo.git(&["checkout", "-q", "side"]);
    repo.set_clock(1_700_200_000);
    let side = repo.commit_file("b.txt", "1\n", "side child");
    let open = repo.open();
    let page = open.log(&LogQuery::default()).unwrap();
    let order = ids(&page.rows);
    assert_eq!(order.len(), 4);
    for row in &page.rows {
        let position = order
            .iter()
            .position(|id| *id == row.commit.id.as_str())
            .unwrap();
        for parent in &row.commit.parents {
            let parent_position = order.iter().position(|id| *id == parent.as_str()).unwrap();
            assert!(parent_position > position, "{order:?}");
        }
    }
    let position = |id: &str| order.iter().position(|row| *row == id).unwrap();
    assert!(position(&parent) > position(&skewed));
    assert!(position(&parent) > position(&side));
    assert_eq!(position(&base), 3);
    assert!(page.rows[..3].iter().all(|row| !row.edges.is_empty()));
    let mut paged = Vec::new();
    let mut skip = 0;
    loop {
        let page = open
            .log(&LogQuery {
                skip,
                limit: 1,
                ..LogQuery::default()
            })
            .unwrap();
        skip += page.rows.len();
        paged.extend(page.rows);
        if !page.has_more {
            break;
        }
    }
    assert_eq!(paged, page.rows);
}
