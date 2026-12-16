use crate::support::{TestRepo, watch_main, write_file};

#[test]
fn ignored_files_produce_no_events() {
    let repo = TestRepo::new();
    repo.commit_file(".gitignore", "build/\n*.log\n", "ignore rules");
    repo.commit_file("nested/tracked.txt", "tracked\n", "nested");
    let (_watcher, changes) = watch_main(&repo);
    repo.write("build/out/app.bin", "binary\n");
    repo.write("debug.log", "log\n");
    repo.write("nested/trace.log", "log\n");
    changes.assert_quiet();
    repo.write("build/out/app.bin", "changed\n");
    std::fs::remove_file(repo.path.join("debug.log")).unwrap();
    changes.assert_quiet();
}

#[test]
fn git_objects_and_logs_produce_no_events() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let (_watcher, changes) = watch_main(&repo);
    let git_dir = repo.git_dir();
    write_file(&git_dir.join("objects/ab/cdef0123"), "object\n");
    write_file(&git_dir.join("objects/pack/test.pack"), "pack\n");
    write_file(&git_dir.join("logs/refs/heads/extra"), "log\n");
    write_file(&git_dir.join("index.lock"), "lock\n");
    std::fs::remove_file(git_dir.join("index.lock")).unwrap();
    changes.assert_quiet();
}

#[test]
fn writing_objects_with_git_produces_no_events() {
    let repo = TestRepo::new();
    repo.commit_file(".gitignore", "*.bin\n", "ignore rules");
    repo.write("data.bin", "payload\n");
    let (_watcher, changes) = watch_main(&repo);
    repo.git(&["hash-object", "-w", "data.bin"]);
    changes.assert_quiet();
}

#[test]
fn reloads_ignore_rules_when_a_gitignore_changes() {
    let repo = TestRepo::new();
    repo.commit_file(".gitignore", "*.log\n", "ignore rules");
    let (_watcher, changes) = watch_main(&repo);
    repo.write("sub/.gitignore", "*.txt\n");
    changes.wait_for("gitignore change", |seen| {
        seen.files_changed.contains(&repo.path)
    });
    changes.settle();
    repo.write("sub/notes.txt", "ignored now\n");
    changes.assert_quiet();
    repo.write("notes.txt", "not ignored at the root\n");
    changes.wait_for("root text file", |seen| {
        seen.files_changed.contains(&repo.path)
    });
}
