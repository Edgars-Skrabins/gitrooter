use gitrooter_app::diff_view::{
    DiffLayout, DiffModel, DiffRow, HunkRef, LineRef, LineSelection, PatchDirection,
};
use gitrooter_git::{DiffLineKind, DiffRequest, DiffTarget};

use crate::support::TestRepo;

const ORIGINAL: &str =
    "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\ntwelve\n";
const CHANGED: &str =
    "one\nTWO\nextra\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\nELEVEN\ntwelve\n";

fn select(model: &DiffModel, path: &str, wanted: &[(DiffLineKind, &str)]) -> LineSelection {
    let file = model
        .files()
        .iter()
        .position(|entry| entry.path == path)
        .unwrap();
    let rows: Vec<usize> = model
        .rows()
        .iter()
        .enumerate()
        .filter_map(|(index, row)| match row {
            DiffRow::Line(line) if line.file == file => {
                let diff_line = model.line(*line).unwrap();
                wanted
                    .iter()
                    .any(|(kind, text)| diff_line.kind == *kind && diff_line.text == *text)
                    .then_some(index)
            }
            _ => None,
        })
        .collect();
    assert_eq!(rows.len(), wanted.len());
    let mut selection = LineSelection::new(file);
    for row in rows {
        for line in model.line_refs(row..row + 1) {
            selection.insert(line);
        }
    }
    selection
}

fn two_hunks() -> TestRepo {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", ORIGINAL);
    repo.write("a.txt", CHANGED);
    repo
}

#[test]
fn stages_exactly_one_selected_line() {
    let repo = two_hunks();
    let model = repo.model(false);
    let selection = select(&model, "a.txt", &[(DiffLineKind::Added, "extra")]);
    let patch = model
        .selection_patch(&selection, PatchDirection::Forward)
        .unwrap();
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(repo.cached_changes(), vec!["+extra"]);
    assert_eq!(repo.read("a.txt"), CHANGED);
}

#[test]
fn stages_a_removed_and_added_pair_from_the_second_hunk() {
    let repo = two_hunks();
    let model = repo.model(false);
    let selection = select(
        &model,
        "a.txt",
        &[
            (DiffLineKind::Removed, "eleven"),
            (DiffLineKind::Added, "ELEVEN"),
        ],
    );
    let patch = model
        .selection_patch(&selection, PatchDirection::Forward)
        .unwrap();
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(repo.cached_changes(), vec!["-eleven", "+ELEVEN"]);
}

#[test]
fn stages_lines_across_hunks_with_shifted_positions() {
    let repo = two_hunks();
    let model = repo.model(false);
    let selection = select(
        &model,
        "a.txt",
        &[
            (DiffLineKind::Added, "extra"),
            (DiffLineKind::Removed, "eleven"),
        ],
    );
    let patch = model
        .selection_patch(&selection, PatchDirection::Forward)
        .unwrap();
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(repo.cached_changes(), vec!["+extra", "-eleven"]);
}

#[test]
fn stages_a_whole_hunk() {
    let repo = two_hunks();
    let model = repo.model(false);
    assert_eq!(model.file_diff(0).unwrap().hunks.len(), 2);
    let patch = model
        .hunk_patch(HunkRef { file: 0, hunk: 0 }, PatchDirection::Forward)
        .unwrap();
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(repo.cached_changes(), vec!["-two", "+TWO", "+extra"]);
    assert_eq!(repo.unstaged_changes(), vec!["-eleven", "+ELEVEN"]);
}

#[test]
fn unstages_one_line_of_staged_changes() {
    let repo = two_hunks();
    repo.git(&["add", "a.txt"]);
    let model = repo.model(true);
    let selection = select(&model, "a.txt", &[(DiffLineKind::Removed, "two")]);
    let patch = model
        .selection_patch(&selection, PatchDirection::Reverse)
        .unwrap();
    repo.open().unstage_patch(&patch).unwrap();
    assert_eq!(
        repo.cached_changes(),
        vec!["+TWO", "+extra", "-eleven", "+ELEVEN"]
    );
    assert_eq!(repo.unstaged_changes(), vec!["-two"]);
}

#[test]
fn unstages_a_line_after_a_hunk_that_stays_staged() {
    let repo = two_hunks();
    repo.git(&["add", "a.txt"]);
    let model = repo.model(true);
    let selection = select(&model, "a.txt", &[(DiffLineKind::Added, "ELEVEN")]);
    let patch = model
        .selection_patch(&selection, PatchDirection::Reverse)
        .unwrap();
    repo.open().unstage_patch(&patch).unwrap();
    assert_eq!(
        repo.cached_changes(),
        vec!["-two", "+TWO", "+extra", "-eleven"]
    );
}

#[test]
fn discards_one_line_from_the_work_tree() {
    let repo = two_hunks();
    let model = repo.model(false);
    let selection = select(&model, "a.txt", &[(DiffLineKind::Added, "extra")]);
    let patch = model
        .selection_patch(&selection, PatchDirection::Reverse)
        .unwrap();
    repo.open().discard_patch(&patch).unwrap();
    assert_eq!(repo.read("a.txt"), CHANGED.replace("extra\n", ""));
    assert!(repo.cached_changes().is_empty());
}

#[test]
fn unstages_part_and_all_of_a_new_file() {
    let repo = TestRepo::new();
    repo.commit_file("base.txt", "base\n");
    repo.write("new file é.txt", "a\nb\nc\n");
    repo.git(&["add", "-A"]);
    let model = repo.model(true);
    let selection = select(&model, "new file é.txt", &[(DiffLineKind::Added, "b")]);
    let patch = model
        .selection_patch(&selection, PatchDirection::Reverse)
        .unwrap();
    repo.open().unstage_patch(&patch).unwrap();
    assert_eq!(repo.cached_changes(), vec!["+a", "+c"]);
    repo.git(&["reset", "-q"]);
    repo.git(&["add", "-A"]);
    let model = repo.model(true);
    let patch = model
        .hunk_patch(HunkRef { file: 0, hunk: 0 }, PatchDirection::Reverse)
        .unwrap();
    repo.open().unstage_patch(&patch).unwrap();
    assert!(repo.cached_changes().is_empty());
    assert!(
        repo.git(&["ls-files"])
            .lines()
            .all(|line| line == "base.txt")
    );
}

#[test]
fn stages_part_and_all_of_a_deleted_file() {
    let repo = TestRepo::new();
    repo.commit_file("gone.txt", "a\nb\nc\n");
    std::fs::remove_file(repo.path.join("gone.txt")).unwrap();
    let model = repo.model(false);
    let selection = select(&model, "gone.txt", &[(DiffLineKind::Removed, "b")]);
    let patch = model
        .selection_patch(&selection, PatchDirection::Forward)
        .unwrap();
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(repo.cached_changes(), vec!["-b"]);
    repo.git(&["reset", "-q"]);
    let model = repo.model(false);
    let patch = model
        .hunk_patch(HunkRef { file: 0, hunk: 0 }, PatchDirection::Forward)
        .unwrap();
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(repo.cached_changes(), vec!["-a", "-b", "-c"]);
    assert!(repo.git(&["ls-files"]).is_empty());
}

#[test]
fn stages_changes_at_the_end_of_a_file_without_newline() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\nb");
    repo.write("a.txt", "a\nc");
    let model = repo.model(false);
    let selection = select(
        &model,
        "a.txt",
        &[(DiffLineKind::Removed, "b"), (DiffLineKind::Added, "c")],
    );
    let patch = model
        .selection_patch(&selection, PatchDirection::Forward)
        .unwrap();
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(repo.git(&["show", ":a.txt"]), "a\nc");
}

#[test]
fn stages_lines_in_one_file_of_many() {
    let repo = TestRepo::new();
    repo.commit_file("x/first.txt", "1\n2\n");
    repo.commit_file("x/second.txt", "1\n2\n");
    repo.write("x/first.txt", "1\nfirst\n2\n");
    repo.write("x/second.txt", "1\nsecond\nmore\n2\n");
    let model = repo.model(false);
    assert_eq!(model.files().len(), 2);
    let selection = select(&model, "x/second.txt", &[(DiffLineKind::Added, "more")]);
    assert_eq!(selection.file(), 1);
    let patch = model
        .selection_patch(&selection, PatchDirection::Forward)
        .unwrap();
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(repo.cached_changes(), vec!["+more"]);
}

fn select_raw(model: &DiffModel, wanted: &[(DiffLineKind, &[u8])]) -> LineSelection {
    let mut selection = LineSelection::new(0);
    for (hunk_index, hunk) in model.file_diff(0).unwrap().hunks.iter().enumerate() {
        for (line_index, line) in hunk.lines.iter().enumerate() {
            if wanted
                .iter()
                .any(|(kind, raw)| line.kind == *kind && line.raw == *raw)
            {
                selection.insert(LineRef {
                    file: 0,
                    hunk: hunk_index,
                    line: line_index,
                });
            }
        }
    }
    assert_eq!(selection.len(), wanted.len());
    selection
}

#[test]
fn stages_a_latin1_line_byte_for_byte() {
    let repo = TestRepo::new();
    repo.commit_bytes("a.txt", b"one\ncaf\xe9\nthree\n");
    repo.write_bytes("a.txt", b"one\ncaf\xe9\nna\xefve\nthree\nfour\n");
    let model = repo.model(false);
    let selection = select_raw(&model, &[(DiffLineKind::Added, b"na\xefve")]);
    let patch = model
        .selection_patch(&selection, PatchDirection::Forward)
        .unwrap();
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(
        repo.staged_bytes("a.txt"),
        b"one\ncaf\xe9\nna\xefve\nthree\n"
    );
    assert_eq!(
        repo.read_bytes("a.txt"),
        b"one\ncaf\xe9\nna\xefve\nthree\nfour\n"
    );
}

#[test]
fn stages_a_single_line_of_a_crlf_file() {
    let repo = TestRepo::new();
    repo.commit_bytes("a.txt", b"one\r\ntwo\r\nthree\r\nfour\r\n");
    repo.write_bytes("a.txt", b"one\r\nTWO\r\nthree\r\nFOUR\r\n");
    let model = repo.model(false);
    let selection = select_raw(
        &model,
        &[
            (DiffLineKind::Removed, b"two\r"),
            (DiffLineKind::Added, b"TWO\r"),
        ],
    );
    let patch = model
        .selection_patch(&selection, PatchDirection::Forward)
        .unwrap();
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(
        repo.staged_bytes("a.txt"),
        b"one\r\nTWO\r\nthree\r\nfour\r\n"
    );
}

#[test]
fn stages_a_line_of_a_mixed_line_ending_file() {
    let repo = TestRepo::new();
    repo.commit_bytes("a.txt", b"one\r\ntwo\nthree\r\nfour\n");
    repo.write_bytes("a.txt", b"one\r\ntwo\nadded\r\nthree\r\nfour\nlast\n");
    let model = repo.model(false);
    let selection = select_raw(&model, &[(DiffLineKind::Added, b"added\r")]);
    let patch = model
        .selection_patch(&selection, PatchDirection::Forward)
        .unwrap();
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(
        repo.staged_bytes("a.txt"),
        b"one\r\ntwo\nadded\r\nthree\r\nfour\n"
    );
}

#[test]
fn discards_a_single_line_of_a_crlf_file() {
    let repo = TestRepo::new();
    repo.commit_bytes("a.txt", b"one\r\ntwo\r\nthree\r\n");
    repo.write_bytes("a.txt", b"one\r\nTWO\r\nthree\r\nextra\r\n");
    let model = repo.model(false);
    let selection = select_raw(&model, &[(DiffLineKind::Added, b"extra\r")]);
    let patch = model
        .selection_patch(&selection, PatchDirection::Reverse)
        .unwrap();
    repo.open().discard_patch(&patch).unwrap();
    assert_eq!(repo.read_bytes("a.txt"), b"one\r\nTWO\r\nthree\r\n");
}

#[test]
fn stages_the_deletion_of_an_executable_file() {
    let repo = TestRepo::new();
    repo.write("run.sh", "echo one\necho two\n");
    repo.git(&["add", "run.sh"]);
    repo.git(&["update-index", "--chmod=+x", "run.sh"]);
    repo.git(&["commit", "-q", "-m", "executable"]);
    std::fs::remove_file(repo.path.join("run.sh")).unwrap();
    let model = repo.model(false);
    let patch = model
        .hunk_patch(HunkRef { file: 0, hunk: 0 }, PatchDirection::Forward)
        .unwrap();
    assert!(String::from_utf8_lossy(&patch).contains("deleted file mode 100755\n"));
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(repo.git(&["ls-files", "--", "run.sh"]), "");
}

#[test]
fn unstages_a_new_executable_file() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n");
    repo.write("run.sh", "echo one\n");
    repo.git(&["add", "run.sh"]);
    repo.git(&["update-index", "--chmod=+x", "run.sh"]);
    let model = repo.model(true);
    let patch = model
        .hunk_patch(HunkRef { file: 0, hunk: 0 }, PatchDirection::Reverse)
        .unwrap();
    assert!(String::from_utf8_lossy(&patch).contains("new file mode 100755\n"));
    repo.open().unstage_patch(&patch).unwrap();
    assert_eq!(repo.git(&["ls-files", "--", "run.sh"]), "");
    assert_eq!(repo.read("run.sh"), "echo one\n");
}

struct Ending {
    old: &'static [u8],
    new: &'static [u8],
    wanted: &'static [(DiffLineKind, &'static [u8])],
    forward: &'static [u8],
    reverse: &'static [u8],
}

const ENDINGS: &[Ending] = &[
    Ending {
        old: b"a",
        new: b"a\nb\n",
        wanted: &[(DiffLineKind::Added, b"b")],
        forward: b"a\nb\n",
        reverse: b"a\n",
    },
    Ending {
        old: b"a\nb\n",
        new: b"a",
        wanted: &[(DiffLineKind::Removed, b"b")],
        forward: b"a\n",
        reverse: b"a\nb\n",
    },
    Ending {
        old: b"a\nb",
        new: b"a\nc\nd\n",
        wanted: &[(DiffLineKind::Added, b"d")],
        forward: b"a\nb\nd\n",
        reverse: b"a\nc\n",
    },
    Ending {
        old: b"a\nb",
        new: b"a\nc\n",
        wanted: &[(DiffLineKind::Removed, b"b")],
        forward: b"a\n",
        reverse: b"a\nb\nc\n",
    },
    Ending {
        old: b"a\nb\nc\n",
        new: b"a\nx",
        wanted: &[(DiffLineKind::Added, b"x")],
        forward: b"a\nb\nc\nx",
        reverse: b"a\n",
    },
    Ending {
        old: b"a",
        new: b"a\nb\nc",
        wanted: &[(DiffLineKind::Added, b"b")],
        forward: b"a\nb\n",
        reverse: b"a\nc",
    },
    Ending {
        old: b"x\r\na",
        new: b"x\r\na\r\nb\r\n",
        wanted: &[(DiffLineKind::Added, b"b\r")],
        forward: b"x\r\na\r\nb\r\n",
        reverse: b"x\r\na\r\n",
    },
    Ending {
        old: b"x\r\na",
        new: b"x\r\nb\r\nc\r\n",
        wanted: &[(DiffLineKind::Added, b"c\r")],
        forward: b"x\r\na\r\nc\r\n",
        reverse: b"x\r\nb\r\n",
    },
];

#[test]
fn line_changes_never_join_lines_at_a_missing_final_newline() {
    for ending in ENDINGS {
        let name = format!(
            "{} to {}",
            String::from_utf8_lossy(ending.old),
            String::from_utf8_lossy(ending.new)
        );
        let repo = TestRepo::new();
        repo.commit_bytes("a.txt", ending.old);
        repo.write_bytes("a.txt", ending.new);
        let model = repo.model(false);
        let selection = select_raw(&model, ending.wanted);
        let patch = |direction| model.selection_patch(&selection, direction).unwrap();
        repo.open()
            .stage_patch(patch(PatchDirection::Forward))
            .unwrap();
        assert_eq!(repo.staged_bytes("a.txt"), ending.forward, "stage {name:?}");
        repo.git(&["add", "a.txt"]);
        repo.open()
            .unstage_patch(patch(PatchDirection::Reverse))
            .unwrap();
        assert_eq!(
            repo.staged_bytes("a.txt"),
            ending.reverse,
            "unstage {name:?}"
        );
        repo.open()
            .discard_patch(patch(PatchDirection::Reverse))
            .unwrap();
        assert_eq!(repo.read_bytes("a.txt"), ending.reverse, "discard {name:?}");
    }
}

#[test]
fn hunks_without_context_stay_in_their_place() {
    let numbered: Vec<String> = (1..=201).map(|line| format!("line {line}\n")).collect();
    let original = numbered.concat();
    let changed = |position: usize, removed: usize, added: &str| {
        let mut lines = numbered.clone();
        lines.splice(position..position + removed, [added.to_owned()]);
        lines.concat()
    };
    for position in [0, 1, 10, 200] {
        for (removed, added) in [(0, "new\n"), (1, ""), (1, "new\n"), (0, "line 10\n")] {
            let changed = changed(position, removed, added);
            let repo = TestRepo::new();
            repo.commit_file("a.txt", &original);
            repo.write("a.txt", &changed);
            let model = |staged| {
                let mut request = DiffRequest::new(DiffTarget::WorkingTree { staged });
                request.context_lines = 0;
                DiffModel::new(repo.open().diff(&request).unwrap(), DiffLayout::Unified)
            };
            let hunk = |staged, direction| {
                model(staged)
                    .hunk_patch(HunkRef { file: 0, hunk: 0 }, direction)
                    .unwrap()
            };
            let staged = || String::from_utf8(repo.staged_bytes("a.txt")).unwrap();
            repo.open()
                .stage_patch(hunk(false, PatchDirection::Forward))
                .unwrap();
            assert!(staged() == changed, "stage {removed} {added:?} {position}");
            repo.open()
                .unstage_patch(hunk(true, PatchDirection::Reverse))
                .unwrap();
            assert!(
                staged() == original,
                "unstage {removed} {added:?} {position}"
            );
            repo.open()
                .discard_patch(hunk(false, PatchDirection::Reverse))
                .unwrap();
            assert!(
                repo.read("a.txt") == original,
                "discard {removed} {added:?} {position}"
            );
        }
    }
}

#[test]
fn single_lines_without_context_stay_in_their_place() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "one\ntwo\nthree\nfour\nfive\nsix\n");
    repo.write("a.txt", "one\nTWO\nTHREE\nfour\nadded\nfive\nsix\n");
    let mut request = DiffRequest::new(DiffTarget::WorkingTree { staged: false });
    request.context_lines = 0;
    let model = DiffModel::new(repo.open().diff(&request).unwrap(), DiffLayout::Unified);
    let selection = select(
        &model,
        "a.txt",
        &[
            (DiffLineKind::Removed, "three"),
            (DiffLineKind::Added, "THREE"),
            (DiffLineKind::Added, "added"),
        ],
    );
    let patch = model
        .selection_patch(&selection, PatchDirection::Forward)
        .unwrap();
    repo.open().stage_patch(&patch).unwrap();
    assert_eq!(
        repo.staged_bytes("a.txt"),
        b"one\ntwo\nTHREE\nfour\nadded\nfive\nsix\n"
    );
}
