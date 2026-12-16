use gitrooter_git::ResetMode;

use crate::support::TestRepo;

fn two_commits() -> (TestRepo, String) {
    let repo = TestRepo::new();
    let first = repo.commit_file("a.txt", "a\n", "first");
    repo.commit_file("a.txt", "b\n", "second");
    (repo, first)
}

#[test]
fn resets_softly_keeping_the_index() {
    let (repo, first) = two_commits();
    repo.open()
        .reset(&repo.id(&first), ResetMode::Soft)
        .unwrap();
    assert_eq!(repo.head(), first);
    assert_eq!(repo.staged("a.txt"), "b");
    assert_eq!(repo.read("a.txt"), "b\n");
}

#[test]
fn resets_mixed_keeping_the_working_tree() {
    let (repo, first) = two_commits();
    repo.open()
        .reset(&repo.id(&first), ResetMode::Mixed)
        .unwrap();
    assert_eq!(repo.head(), first);
    assert_eq!(repo.staged("a.txt"), "a");
    assert_eq!(repo.read("a.txt"), "b\n");
}

#[test]
fn resets_hard_discarding_everything() {
    let (repo, first) = two_commits();
    repo.write("a.txt", "local\n");
    repo.open()
        .reset(&repo.id(&first), ResetMode::Hard)
        .unwrap();
    assert_eq!(repo.head(), first);
    assert_eq!(repo.staged("a.txt"), "a");
    assert_eq!(repo.read("a.txt"), "a\n");
}
