use std::path::Path;
use std::process::Command;

use gitrooter_store::{AddedRepository, RepositoryRegistry, StorePaths};
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git must be installed");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn real_linked_worktrees_resolve_to_their_main_repository() {
    let dir = TempDir::new().unwrap();
    let paths = StorePaths::new(dir.path().join("config"), dir.path().join("data"));
    let main = dir.path().join("project");
    std::fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "--quiet"]);
    git(
        &main,
        &["commit", "--quiet", "--allow-empty", "-m", "initial"],
    );
    let feature = dir.path().join("project-feature");
    git(
        &main,
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "feature",
            &feature.to_string_lossy(),
        ],
    );

    let mut registry = RepositoryRegistry::load(&paths).unwrap().value;
    let added = registry.add(&feature, None).unwrap();
    assert!(matches!(added, AddedRepository::New(_)));
    assert_eq!(added.entry().path, dunce::canonicalize(&main).unwrap());
    assert_eq!(added.entry().display_name, "project");

    let again = registry.add(&main, None).unwrap();
    assert_eq!(again, AddedRepository::Existing(added.entry().clone()));
    assert_eq!(registry.find_by_path(&feature), Some(added.entry()));

    let reloaded = RepositoryRegistry::load(&paths).unwrap().value;
    assert_eq!(reloaded.list(), vec![added.entry()]);
}
