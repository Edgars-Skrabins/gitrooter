use gitrooter_git::{CancelFlag, Error, GraphRow, LogQuery, LogReader, Repository};

use crate::generated_history::generated_history;
use crate::support::TestRepo;

const COMMITS: usize = 2_000;
const SKEWED: usize = COMMITS - 100;

fn read(reader: &mut LogReader, limit: usize) -> (Vec<GraphRow>, bool) {
    let mut rows = Vec::new();
    let has_more = reader
        .read(limit, &CancelFlag::new(), |part| part.append_to(&mut rows))
        .unwrap();
    (rows, has_more)
}

fn search(text: &str) -> LogQuery {
    LogQuery {
        search: Some(text.to_owned()),
        ..LogQuery::default()
    }
}

fn everything(repo: &Repository, query: &LogQuery) -> Vec<GraphRow> {
    let page = repo
        .log(&LogQuery {
            limit: COMMITS,
            ..query.clone()
        })
        .unwrap();
    assert!(!page.has_more);
    page.rows
}

fn assert_same_pages(repo: &Repository, query: &LogQuery, limit: usize, releases: bool) {
    let mut reader = repo.read_log(query).unwrap();
    let mut skip = 0;
    loop {
        let expected = repo
            .log(&LogQuery {
                skip,
                limit,
                ..query.clone()
            })
            .unwrap();
        let (rows, has_more) = read(&mut reader, limit);
        assert_eq!(rows, expected.rows, "rows after {skip}");
        assert_eq!(has_more, expected.has_more);
        skip += rows.len();
        if !has_more {
            break;
        }
        if releases {
            reader.release();
        }
    }
    assert_eq!(read(&mut reader, limit), (Vec::new(), false));
}

fn pages(repo: &Repository, query: &LogQuery, limit: usize) -> Vec<GraphRow> {
    let mut reader = repo.read_log(query).unwrap();
    let mut rows = Vec::new();
    loop {
        let (page, has_more) = read(&mut reader, limit);
        rows.extend(page);
        if !has_more {
            return rows;
        }
    }
}

#[test]
fn pages_continue_like_a_full_walk() {
    let repo = generated_history(COMMITS, None);
    let query = LogQuery::default();
    let full = everything(&repo.open(), &query);
    assert_eq!(full.len(), COMMITS);
    assert!(full.iter().any(|row| row.commit.parents.len() == 2));
    assert_eq!(pages(&repo.open(), &query, 7), full);
    assert_same_pages(&repo.open(), &query, 400, false);
    assert_same_pages(&repo.open(), &query, 700, true);
    repo.git(&["commit-graph", "write", "--reachable"]);
    assert_eq!(pages(&repo.open(), &query, 7), full);
    assert_same_pages(&repo.open(), &query, 700, true);
}

#[test]
fn pages_continue_after_clock_skew() {
    let repo = generated_history(COMMITS, Some(SKEWED));
    let query = LogQuery::default();
    let full = everything(&repo.open(), &query);
    assert_eq!(full.len(), COMMITS);
    assert_eq!(pages(&repo.open(), &query, 500), full);
    for releases in [false, true] {
        assert_same_pages(&repo.open(), &query, 500, releases);
        assert_same_pages(&repo.open(), &query, 170, releases);
    }
}

#[test]
fn searches_continue_between_pages() {
    let repo = generated_history(COMMITS, None);
    let open = repo.open();
    let query = search("parser");
    let full = everything(&open, &query);
    assert_eq!(full.len(), COMMITS / 20);
    assert_eq!(pages(&open, &query, 7), full);
    assert_same_pages(&open, &query, 30, false);
    assert_same_pages(&open, &query, 30, true);
}

#[test]
fn a_shallow_clone_ends_at_its_boundary() {
    let repo = generated_history(COMMITS, None);
    let source = format!("file:///{}", repo.path.display()).replace('\\', "/");
    let clone = repo.sibling("shallow");
    let clone_text = clone.to_string_lossy().into_owned();
    repo.git(&["clone", "-q", "--depth", "30", &source, &clone_text]);
    let expected = repo.git_in(&clone, &["rev-list", "--count", "--all"]);
    let shallow = Repository::open(&clone).unwrap();
    let full = everything(&shallow, &LogQuery::default());
    assert_eq!(full.len().to_string(), expected);
    assert!(full.last().unwrap().edges.is_empty());
    assert_eq!(pages(&shallow, &LogQuery::default(), 7), full);
}

#[test]
fn a_match_is_reported_before_the_search_ends() {
    let repo = generated_history(COMMITS, None);
    let open = repo.open();
    let query = search("parser");
    let mut parts = Vec::new();
    let cancel = CancelFlag::new();
    let mut reader = open.read_log(&query).unwrap();
    let stopped = reader.read(COMMITS, &cancel, |part| {
        parts.push(part);
        cancel.cancel();
    });
    assert!(matches!(stopped, Err(Error::Cancelled)));
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].rows.len(), 1);
    assert!(parts[0].rows[0].edges.is_empty());
    let (rows, has_more) = read(&mut reader, COMMITS);
    assert!(!has_more);
    assert_eq!(rows, everything(&open, &query));
    assert_eq!(rows[0].commit, parts[0].rows[0].commit);
}

#[test]
fn a_stopped_page_can_be_read_again() {
    let repo = generated_history(COMMITS, None);
    let open = repo.open();
    let mut reader = open.read_log(&LogQuery::default()).unwrap();
    let mut rows = read(&mut reader, 300).0;
    let cancel = CancelFlag::new();
    cancel.cancel();
    let stopped = reader.read(300, &cancel, |_| panic!("nothing is reported"));
    assert!(matches!(stopped, Err(Error::Cancelled)));
    rows.extend(read(&mut reader, COMMITS).0);
    assert_eq!(rows, everything(&open, &LogQuery::default()));
}

#[test]
fn a_reader_keeps_its_start_when_a_branch_moves() {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "1\n", "first");
    let second = repo.commit_file("a.txt", "2\n", "second");
    let mut reader = repo.open().read_log(&LogQuery::default()).unwrap();
    assert_eq!(read(&mut reader, 1).0[0].commit.id.as_str(), second);
    repo.commit_file("a.txt", "3\n", "third");
    reader.release();
    let (rows, has_more) = read(&mut reader, 5);
    assert!(!has_more);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].commit.id.as_str(), first);
}
