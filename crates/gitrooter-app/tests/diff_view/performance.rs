use std::time::{Duration, Instant};

use gitrooter_app::diff_view::{
    DiffLayout, DiffModel, DiffViewController, Highlighter, decorate_file,
};
use gitrooter_git::{ChangeKind, Diff, DiffLine, DiffLineKind, FileDiff, Hunk};
use slint::Model;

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

#[test]
#[ignore]
fn converts_a_twenty_thousand_line_diff_for_the_view() {
    let diff = large_diff(100, 200);
    let controller = DiffViewController::new();
    let started = Instant::now();
    controller.set_diff(diff);
    let open_time = started.elapsed();
    let rows = controller.rows();
    let started = Instant::now();
    let visible: usize = (0..60).filter_map(|row| rows.row_data(row)).count();
    let visible_time = started.elapsed();
    let started = Instant::now();
    let plain = rows.iter().count();
    let plain_time = started.elapsed();
    let started = Instant::now();
    while controller.is_decorating() {
        controller.apply_decorations();
        std::thread::sleep(Duration::from_millis(2));
    }
    controller.apply_decorations();
    let decorate_time = started.elapsed();
    let started = Instant::now();
    let segments: usize = rows.iter().map(|row| row.left.segments.row_count()).sum();
    let decorated_time = started.elapsed();
    println!("set_diff: {} rows in {open_time:?}", rows.row_count());
    println!("first {visible} rows converted in {visible_time:?}");
    println!("all {plain} plain rows converted in {plain_time:?}");
    println!("background decoration finished in {decorate_time:?}");
    println!("all decorated rows converted ({segments} segments) in {decorated_time:?}");
    assert_eq!(plain, 20_200);
    assert!(open_time.as_millis() < 300);
}
