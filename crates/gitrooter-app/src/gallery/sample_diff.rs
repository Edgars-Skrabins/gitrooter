use gitrooter_git::{ChangeKind, Diff, DiffLine, DiffLineKind, FileDiff, Hunk};

pub fn multi_file() -> Diff {
    Diff {
        files: vec![
            log_rs(),
            file(
                "tools/watch/main.go",
                ChangeKind::Modified,
                vec![hunk(
                    18,
                    18,
                    "func main() {",
                    &[
                        " \tflag.Parse()",
                        " \tpaths := flag.Args()",
                        "-\tif len(paths) == 0 {",
                        "-\t\tlog.Fatal(\"no paths given\")",
                        "+\tif len(paths) == 0 && *root == \"\" {",
                        "+\t\tlog.Fatal(\"usage: watch [-root dir] [paths...]\")",
                        " \t}",
                        "+\tdebounce := time.Duration(*delay) * time.Millisecond",
                        " \twatcher, err := fsnotify.NewWatcher()",
                    ],
                )],
            ),
            file(
                "scripts/release.py",
                ChangeKind::Modified,
                vec![
                    hunk(
                        1,
                        1,
                        "",
                        &[
                            " import argparse",
                            "+import hashlib",
                            " import subprocess",
                            " ",
                            " VERSION_FILE = \"Cargo.toml\"",
                        ],
                    ),
                    hunk(
                        40,
                        41,
                        "def build(target):",
                        &[
                            "     args = [\"cargo\", \"build\", \"--release\", \"--target\", target]",
                            "-    subprocess.run(args, check=True)",
                            "+    result = subprocess.run(args, check=True, capture_output=True)",
                            "+    digest = hashlib.sha256(result.stdout).hexdigest()  # reproducibility check",
                            "+    print(f\"built {target}: {digest[:12]}\")",
                            "     return artifact_path(target)",
                        ],
                    ),
                ],
            ),
            renamed(
                "src/repository/mod.rs",
                "src/repository.rs",
                vec![hunk(
                    3,
                    3,
                    "",
                    &[
                        " use crate::error::Result;",
                        "-use crate::repository::cache::ObjectCache;",
                        "+use crate::cache::ObjectCache;",
                        " ",
                        " pub struct Repository {",
                    ],
                )],
            ),
            file(
                "docs/worktrees.md",
                ChangeKind::Added,
                vec![hunk(
                    0,
                    1,
                    "",
                    &[
                        "+# Worktrees",
                        "+",
                        "+GitRooter lists every worktree of a repository with its branch,",
                        "+its change counts and **live diffs** while agents work.",
                        "+",
                        "+- `Open in new window` roots a window at the worktree",
                        "+- `Prune` removes stale entries",
                    ],
                )],
            ),
            file(
                "docs/legacy-notes.md",
                ChangeKind::Deleted,
                vec![hunk(
                    1,
                    0,
                    "",
                    &["-# Legacy notes", "-", "-These notes moved to the wiki."],
                )],
            ),
            binary("assets/logo.png"),
            truncated("fixtures/large-history.json", 48_210, 47_995),
        ],
    }
}

pub fn single_file() -> Diff {
    Diff {
        files: vec![log_rs()],
    }
}

pub fn large(files: usize, lines_per_file: usize) -> Diff {
    Diff {
        files: (0..files)
            .map(|index| {
                let lines: Vec<String> = (0..lines_per_file)
                    .map(|line| match line % 6 {
                        0 => format!("-    let total_{line} = values.iter().map(|value| value * {line}).sum::<u64>();"),
                        1 => format!("+    let total_{line} = values.iter().map(|value| value * {}).sum::<u64>();", line + 1),
                        2 => format!("+    tracing::debug!(\"total {line}: {{}}\", total_{line});"),
                        3 => format!("     // step {line} keeps the running state in sync with the index"),
                        _ => format!("     state.push(Entry::new({line}, \"entry {line}\"));"),
                    })
                    .collect();
                let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
                file(
                    &format!("crates/generated/src/module_{index:03}.rs"),
                    ChangeKind::Modified,
                    vec![hunk(1, 1, "impl State {", &lines)],
                )
            })
            .collect(),
    }
}

fn log_rs() -> FileDiff {
    file(
        "crates/gitrooter-git/src/log.rs",
        ChangeKind::Modified,
        vec![
            hunk(
                12,
                12,
                "use crate::graph::LaneBuilder;",
                &[
                    " const PAGE_SIZE: usize = 500;",
                    "-const MAX_REFS: usize = 64;",
                    "+const MAX_REFS: usize = 128;",
                    " ",
                    " #[derive(Debug, Clone, PartialEq, Eq)]",
                    " pub struct LogQuery {",
                ],
            ),
            hunk(
                41,
                41,
                "impl Repository {",
                &[
                    "     pub fn log(&self, query: &LogQuery) -> Result<LogPage> {",
                    "         let repo = self.gix()?;",
                    "-        let walk = repo.rev_walk(self.heads()?);",
                    "+        let starts = query.resolve_starts(&repo)?;",
                    "+        let walk = repo.rev_walk(starts).sorting(Sorting::ByCommitTime);",
                    "         let mut lanes = LaneBuilder::new(query.skip);",
                    "         let mut rows = Vec::with_capacity(PAGE_SIZE);",
                    "-        for info in walk.all()?.skip(query.skip).take(PAGE_SIZE) {",
                    "+        for info in walk.all()?.skip(query.skip).take(query.limit.unwrap_or(PAGE_SIZE)) {",
                    "             let commit = info?.object()?;",
                    "             rows.push(lanes.push(summary(&commit)?));",
                    "         }",
                    "\\ No newline at end of file",
                ],
            ),
            hunk(
                97,
                98,
                "fn summary(commit: &Commit<'_>) -> Result<CommitSummary> {",
                &[
                    "     let message = commit.message_raw()?;",
                    "-    let subject = message.lines().next().unwrap_or(\"\").to_string();",
                    "+    let subject = first_line(message).trim_end().to_owned();",
                    "     Ok(CommitSummary {",
                    "         id: CommitId::from(commit.id),",
                    "         subject,",
                    "+        is_merge: commit.parent_ids().count() > 1,",
                    "         author: signature(commit.author()?),",
                    "     })",
                    " }",
                ],
            ),
        ],
    )
}

fn hunk(old_start: usize, new_start: usize, section: &str, lines: &[&str]) -> Hunk {
    let mut old_line = old_start;
    let mut new_line = new_start;
    let mut parsed = Vec::new();
    for line in lines {
        let (marker, text) = line.split_at(1);
        let (kind, old, new) = match marker {
            "+" => (DiffLineKind::Added, None, Some(new_line)),
            "-" => (DiffLineKind::Removed, Some(old_line), None),
            "\\" => (DiffLineKind::NoNewline, None, None),
            _ => (DiffLineKind::Context, Some(old_line), Some(new_line)),
        };
        old_line += usize::from(old.is_some());
        new_line += usize::from(new.is_some());
        parsed.push(DiffLine {
            kind,
            old_line: old,
            new_line: new,
            raw: text.as_bytes().to_vec(),
            text: if kind == DiffLineKind::NoNewline {
                text.trim_start().to_owned()
            } else {
                text.to_owned()
            },
        });
    }
    let old_lines = old_line - old_start;
    let new_lines = new_line - new_start;
    let suffix = if section.is_empty() {
        String::new()
    } else {
        format!(" {section}")
    };
    Hunk {
        header: format!("@@ -{old_start},{old_lines} +{new_start},{new_lines} @@{suffix}"),
        old_start,
        old_lines,
        new_start,
        new_lines,
        lines: parsed,
    }
}

fn file(path: &str, status: ChangeKind, hunks: Vec<Hunk>) -> FileDiff {
    let count = |kind: DiffLineKind| {
        hunks
            .iter()
            .flat_map(|hunk| &hunk.lines)
            .filter(|line| line.kind == kind)
            .count()
    };
    FileDiff {
        old_path: (status != ChangeKind::Added).then(|| path.to_owned()),
        new_path: (status != ChangeKind::Deleted).then(|| path.to_owned()),
        status,
        old_mode: None,
        new_mode: None,
        is_binary: false,
        truncated: false,
        ignores_whitespace: false,
        additions: count(DiffLineKind::Added),
        deletions: count(DiffLineKind::Removed),
        hunks,
    }
}

fn renamed(old_path: &str, new_path: &str, hunks: Vec<Hunk>) -> FileDiff {
    FileDiff {
        old_path: Some(old_path.to_owned()),
        ..file(new_path, ChangeKind::Renamed, hunks)
    }
}

fn binary(path: &str) -> FileDiff {
    FileDiff {
        is_binary: true,
        ..file(path, ChangeKind::Modified, Vec::new())
    }
}

fn truncated(path: &str, additions: usize, deletions: usize) -> FileDiff {
    FileDiff {
        truncated: true,
        additions,
        deletions,
        ..file(path, ChangeKind::Modified, Vec::new())
    }
}
