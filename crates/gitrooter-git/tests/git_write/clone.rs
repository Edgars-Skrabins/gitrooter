use gitrooter_git::{Error, Head, Progress, Repository};

use crate::support::{TestRepo, file_url, no_progress, with_origin};

#[test]
fn clones_a_file_url_with_progress() {
    let (repo, origin) = with_origin();
    let dest = repo.sibling("clones").join("copy");
    let mut updates = Vec::new();
    let clone = Repository::clone_with_cli(repo.cli(), &origin.url(), &dest, None, |progress| {
        updates.push(progress)
    })
    .unwrap();
    let info = clone.info().unwrap();
    assert_eq!(info.head, Head::Branch("main".to_owned()));
    assert_eq!(
        std::fs::read_to_string(dest.join("a.txt")).unwrap(),
        "base\n"
    );
    assert!(
        updates
            .iter()
            .any(|progress: &Progress| progress.phase == "Receiving objects"
                && progress.percent == 100),
        "{updates:?}"
    );
}

#[test]
fn fails_to_clone_a_missing_repository() {
    let repo = TestRepo::new();
    let missing = file_url(&repo.sibling("missing.git"));
    let error = Repository::clone_with_cli(
        repo.cli(),
        &missing,
        &repo.sibling("copy"),
        None,
        no_progress,
    )
    .err()
    .unwrap();
    assert!(matches!(error, Error::GitFailed { .. }), "{error:?}");
}

#[test]
fn initializes_a_repository() {
    let repo = TestRepo::new();
    let path = repo.sibling("fresh").join("nested");
    let fresh = Repository::init_with_cli(&path, repo.cli()).unwrap();
    let info = fresh.info().unwrap();
    assert!(!info.is_bare);
    assert!(matches!(info.head, Head::Unborn(_)));
    assert!(path.join(".git").is_dir());
}
