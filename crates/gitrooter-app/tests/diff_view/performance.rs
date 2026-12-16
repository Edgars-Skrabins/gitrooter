use std::time::Instant;

use gitrooter_app::diff_view::{DiffLayout, DiffModel, Highlighter, decorate_file};
use gitrooter_git::{ChangeKind, Diff, DiffLine, DiffLineKind, FileDiff, Hunk};

fn large_diff(files: usize, lines_per_file: usize) -> Diff {
    let files = (0..files)
        .map(|file| {
            let lines: Vec<DiffLine> = (0..lines_per_file)
                .map(|index| {
                    let kind = match index % 4 {
                        0 => DiffLineKind::Removed,
                        1 => DiffLineKind::Added,
                        _ => DiffLineKind::Context,
                    };
                    let text = format!("    let value_{index} = compute({index}, \"text\");");
                    DiffLine {
                        kind,
                        old_line: (kind != DiffLineKind::Added).then_some(index + 1),
                        new_line: (kind != DiffLineKind::Removed).then_some(index + 1),
                        text: text.clone(),
                        raw: text.into_bytes(),
                    }
                })
                .collect();
            FileDiff {
                old_path: Some(format!("src/file_{file}.rs")),
                new_path: Some(format!("src/file_{file}.rs")),
                status: ChangeKind::Modified,
                old_mode: None,
                new_mode: None,
                is_binary: false,
                truncated: false,
                ignores_whitespace: false,
                additions: lines_per_file / 4,
                deletions: lines_per_file / 4,
                hunks: vec![Hunk {
                    header: format!("@@ -1,{lines_per_file} +1,{lines_per_file} @@"),
                    old_start: 1,
                    old_lines: lines_per_file,
                    new_start: 1,
                    new_lines: lines_per_file,
                    lines,
                }],
            }
        })
        .collect();
    Diff { files }
}

#[test]
#[ignore]
fn builds_rows_for_a_twenty_thousand_line_diff() {
    let diff = large_diff(100, 200);
    let started = Instant::now();
    let unified = DiffModel::new(diff.clone(), DiffLayout::Unified);
    let unified_time = started.elapsed();
    let started = Instant::now();
    let split = DiffModel::new(diff, DiffLayout::SideBySide);
    let split_time = started.elapsed();
    println!("unified rows: {} in {unified_time:?}", unified.rows().len());
    println!(
        "side-by-side rows: {} in {split_time:?}",
        split.rows().len()
    );
    assert_eq!(unified.rows().len(), 20_200);
    assert!(unified_time.as_millis() < 100);
    assert!(split_time.as_millis() < 100);
}

#[test]
#[ignore]
fn decorates_a_twenty_thousand_line_diff() {
    let diff = large_diff(100, 200);
    let started = Instant::now();
    let highlighter = Highlighter::new();
    let load_time = started.elapsed();
    let started = Instant::now();
    let decorated: usize = diff
        .files
        .iter()
        .map(|file| decorate_file(&highlighter, file).len())
        .sum();
    let decorate_time = started.elapsed();
    println!("syntax set loaded in {load_time:?}");
    println!("{decorated} hunks decorated in {decorate_time:?}");
    assert_eq!(decorated, 100);
}
