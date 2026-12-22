use gitrooter_git::{ConflictSide, Error, Operation, Repository};

use crate::support::TestRepo;

struct Diverged {
    repo: TestRepo,
    main: String,
    feature: String,
}

fn diverged(feature_contents: &str) -> Diverged {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "base\n", "base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    let feature = repo.commit_file("a.txt", feature_contents, "feature change");
    repo.git(&["checkout", "-q", "main"]);
    let main = repo.commit_file("a.txt", "main\n", "main change");
    Diverged {
        repo,
        main,
        feature,
    }
}

fn assert_conflict(error: Error) {
    assert!(
        matches!(&error, Error::Conflict { paths } if paths == &["a.txt"]),
        "{error:?}"
    );
}

fn operation(repo: &Repository) -> Operation {
    repo.info().unwrap().operation
}

#[test]
fn merges_with_fast_forward_and_without() {
    let repo = TestRepo::new();
    let base = repo.commit_file("a.txt", "a\n", "base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    let feature = repo.commit_file("b.txt", "b\n", "feature");
    repo.git(&["checkout", "-q", "main"]);
    let open = repo.open();
    open.merge("feature", false).unwrap();
    assert_eq!(repo.head(), feature);
    repo.git(&["reset", "-q", "--hard", &base]);
    open.merge("feature", true).unwrap();
    assert_eq!(repo.parents("HEAD"), [base, feature]);
}

#[test]
fn refuses_to_merge_over_local_changes() {
    let setup = diverged("feature\n");
    setup.repo.write("a.txt", "local\n");
    let error = setup.repo.open().merge("feature", false).unwrap_err();
    assert!(matches!(error, Error::UncommittedChanges), "{error:?}");
    assert_eq!(setup.repo.read("a.txt"), "local\n");
}

#[test]
fn aborts_a_conflicted_merge() {
    let setup = diverged("feature\n");
    let open = setup.repo.open();
    assert_conflict(open.merge("feature", false).unwrap_err());
    assert_eq!(operation(&open), Operation::Merge);
    open.abort_operation().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(setup.repo.head(), setup.main);
    assert_eq!(setup.repo.read("a.txt"), "main\n");
}

#[test]
fn continues_a_merge_after_resolving() {
    let setup = diverged("feature\n");
    let open = setup.repo.open();
    assert_conflict(open.merge("feature", true).unwrap_err());
    assert_conflict(open.continue_operation().unwrap_err());
    open.resolve_with("a.txt", ConflictSide::Theirs).unwrap();
    open.continue_operation().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(setup.repo.parents("HEAD"), [setup.main, setup.feature]);
    assert_eq!(setup.repo.read("a.txt"), "feature\n");
}

#[test]
fn aborts_a_conflicted_rebase() {
    let setup = diverged("feature\n");
    setup.repo.git(&["checkout", "-q", "feature"]);
    let open = setup.repo.open();
    assert_conflict(open.rebase("main").unwrap_err());
    assert_eq!(operation(&open), Operation::Rebase);
    open.abort_operation().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(setup.repo.head(), setup.feature);
}

#[test]
fn continues_a_rebase_after_resolving() {
    let setup = diverged("feature\n");
    setup.repo.git(&["checkout", "-q", "feature"]);
    let open = setup.repo.open();
    assert_conflict(open.rebase("main").unwrap_err());
    setup.repo.write("a.txt", "combined\n");
    open.mark_resolved("a.txt").unwrap();
    open.continue_operation().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(setup.repo.parents("HEAD"), [setup.main]);
    assert_eq!(setup.repo.subject("HEAD"), "feature change");
    assert_eq!(setup.repo.read("a.txt"), "combined\n");
}

#[test]
fn refuses_to_rebase_with_local_changes() {
    let setup = diverged("feature\n");
    setup.repo.git(&["checkout", "-q", "feature"]);
    setup.repo.write("a.txt", "local\n");
    let error = setup.repo.open().rebase("main").unwrap_err();
    assert!(matches!(error, Error::UncommittedChanges), "{error:?}");
}

#[test]
fn cherry_picks_commits() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    let first = repo.commit_file("b.txt", "b\n", "first pick");
    let second = repo.commit_file("c.txt", "c\n", "second pick");
    repo.git(&["checkout", "-q", "main"]);
    let main = repo.head();
    repo.open()
        .cherry_pick(&[repo.id(&first), repo.id(&second)])
        .unwrap();
    assert_eq!(repo.subject("HEAD"), "second pick");
    assert_eq!(repo.subject("HEAD~1"), "first pick");
    assert_eq!(repo.parents("HEAD~1"), [main]);
}

#[test]
fn aborts_a_conflicted_cherry_pick() {
    let setup = diverged("feature\n");
    let open = setup.repo.open();
    let feature = setup.repo.id(&setup.feature);
    assert_conflict(open.cherry_pick(&[feature]).unwrap_err());
    assert_eq!(operation(&open), Operation::CherryPick);
    open.abort_operation().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(setup.repo.head(), setup.main);
}

#[test]
fn continues_a_cherry_pick_after_resolving() {
    let setup = diverged("feature\n");
    let open = setup.repo.open();
    let feature = setup.repo.id(&setup.feature);
    assert_conflict(open.cherry_pick(&[feature]).unwrap_err());
    open.resolve_with("a.txt", ConflictSide::Theirs).unwrap();
    open.continue_operation().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(setup.repo.parents("HEAD"), [setup.main]);
    assert_eq!(setup.repo.subject("HEAD"), "feature change");
    assert_eq!(setup.repo.read("a.txt"), "feature\n");
}

#[test]
fn reverts_a_commit() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "base");
    let change = repo.commit_file("a.txt", "b\n", "change");
    repo.open().revert(&repo.id(&change)).unwrap();
    assert_eq!(repo.parents("HEAD"), [change]);
    assert_eq!(repo.subject("HEAD"), "Revert \"change\"");
    assert_eq!(repo.read("a.txt"), "a\n");
}

#[test]
fn cherry_picks_and_reverts_merges_against_the_first_parent() {
    let repo = TestRepo::new();
    let base = repo.commit_file("a.txt", "a\n", "base");
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.commit_file("side.txt", "side\n", "side change");
    repo.git(&["checkout", "-q", "-b", "feature", &base]);
    repo.commit_file("feature.txt", "feature\n", "feature change");
    repo.git(&["merge", "-q", "--no-ff", "-m", "merged side", "side"]);
    let merge = repo.id("HEAD");
    repo.git(&["checkout", "-q", "main"]);
    let open = repo.open();
    open.cherry_pick(std::slice::from_ref(&merge)).unwrap();
    assert_eq!(repo.parents("HEAD"), [base]);
    assert_eq!(repo.subject("HEAD"), "merged side");
    assert!(repo.exists("side.txt") && !repo.exists("feature.txt"));
    repo.git(&["checkout", "-q", "feature"]);
    open.revert(&merge).unwrap();
    assert_eq!(repo.parents("HEAD"), [merge.to_string()]);
    assert!(!repo.exists("side.txt") && repo.exists("feature.txt"));
}

#[test]
fn aborts_and_continues_a_conflicted_revert() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "base");
    let change = repo.commit_file("a.txt", "b\n", "change");
    let latest = repo.commit_file("a.txt", "c\n", "latest");
    let open = repo.open();
    let id = repo.id(&change);
    assert_conflict(open.revert(&id).unwrap_err());
    assert_eq!(operation(&open), Operation::Revert);
    open.abort_operation().unwrap();
    assert_eq!(repo.head(), latest);
    assert_conflict(open.revert(&id).unwrap_err());
    open.resolve_with("a.txt", ConflictSide::Ours).unwrap();
    repo.write("a.txt", "resolved\n");
    open.mark_resolved("a.txt").unwrap();
    open.continue_operation().unwrap();
    assert_eq!(repo.parents("HEAD"), [latest]);
    assert_eq!(repo.read("a.txt"), "resolved\n");
}

fn assert_nothing_left(error: Error, expected: Operation) {
    assert!(
        matches!(error, Error::NothingLeft { operation } if operation == expected),
        "{error:?}"
    );
}

#[test]
fn skips_a_cherry_pick_without_changes() {
    let setup = diverged("feature\n");
    let open = setup.repo.open();
    let feature = setup.repo.id(&setup.feature);
    assert_conflict(open.cherry_pick(&[feature]).unwrap_err());
    open.resolve_with("a.txt", ConflictSide::Ours).unwrap();
    assert_nothing_left(
        open.continue_operation().unwrap_err(),
        Operation::CherryPick,
    );
    setup.repo.write("untracked.txt", "kept\n");
    open.skip_commit().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(setup.repo.head(), setup.main);
    assert_eq!(setup.repo.read("untracked.txt"), "kept\n");
    let main = setup.repo.id("HEAD");
    assert_nothing_left(
        open.cherry_pick(&[main]).unwrap_err(),
        Operation::CherryPick,
    );
    open.skip_commit().unwrap();
    assert_eq!(operation(&open), Operation::None);
}

#[test]
fn skipping_a_cherry_pick_goes_on_with_the_next_commit() {
    let setup = diverged("feature\n");
    let repo = &setup.repo;
    repo.git(&["checkout", "-q", "feature"]);
    let next = repo.commit_file("b.txt", "b\n", "next change");
    repo.git(&["checkout", "-q", "main"]);
    let open = repo.open();
    let commits = [repo.id(&setup.feature), repo.id(&next)];
    assert_conflict(open.cherry_pick(&commits).unwrap_err());
    open.skip_commit().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(repo.parents("HEAD"), [setup.main]);
    assert_eq!(repo.subject("HEAD"), "next change");
    assert_eq!(repo.read("a.txt"), "main\n");
}

#[test]
fn skips_a_revert_without_changes() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "base");
    let change = repo.commit_file("a.txt", "b\n", "change");
    let latest = repo.commit_file("a.txt", "c\n", "latest");
    let open = repo.open();
    assert_conflict(open.revert(&repo.id(&change)).unwrap_err());
    open.resolve_with("a.txt", ConflictSide::Ours).unwrap();
    assert_nothing_left(open.continue_operation().unwrap_err(), Operation::Revert);
    open.skip_commit().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(repo.head(), latest);
}

#[test]
fn skips_a_conflicted_commit_of_a_rebase() {
    let setup = diverged("feature\n");
    setup.repo.git(&["checkout", "-q", "feature"]);
    let open = setup.repo.open();
    assert_conflict(open.rebase("main").unwrap_err());
    open.skip_commit().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(setup.repo.head(), setup.main);
}

#[test]
fn a_rebase_goes_on_when_a_resolved_commit_is_empty() {
    let setup = diverged("feature\n");
    setup.repo.git(&["checkout", "-q", "feature"]);
    let open = setup.repo.open();
    assert_conflict(open.rebase("main").unwrap_err());
    open.resolve_with("a.txt", ConflictSide::Ours).unwrap();
    open.continue_operation().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(setup.repo.head(), setup.main);
}

#[test]
fn merges_cannot_be_skipped() {
    let setup = diverged("feature\n");
    let open = setup.repo.open();
    assert_conflict(open.merge("feature", false).unwrap_err());
    assert!(matches!(
        open.skip_commit().unwrap_err(),
        Error::NoOperationInProgress
    ));
    assert_eq!(operation(&open), Operation::Merge);
}

#[test]
fn reports_when_no_operation_is_in_progress() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "base");
    let open = repo.open();
    assert!(matches!(
        open.abort_operation().unwrap_err(),
        Error::NoOperationInProgress
    ));
    assert!(matches!(
        open.continue_operation().unwrap_err(),
        Error::NoOperationInProgress
    ));
}

#[test]
fn treats_option_like_revisions_as_names() {
    let Diverged { repo, .. } = diverged("feature\n");
    let open = repo.open();
    assert_conflict(open.merge("feature", false).unwrap_err());
    let error = open.merge("--abort", false).unwrap_err();
    assert!(
        matches!(&error, Error::InvalidRefName { name } if name == "--abort"),
        "{error:?}"
    );
    assert_eq!(operation(&open), Operation::Merge);
    assert!(matches!(
        open.rebase("--abort").unwrap_err(),
        Error::InvalidRefName { .. }
    ));
    assert_eq!(operation(&open), Operation::Merge);
}

#[test]
fn other_failures_during_a_conflict_are_not_reported_as_conflicts() {
    let Diverged { repo, .. } = diverged("feature\n");
    let open = repo.open();
    assert_conflict(open.merge("feature", false).unwrap_err());
    let error = open.create_branch("feature", None, false).unwrap_err();
    assert!(matches!(error, Error::GitFailed { .. }), "{error:?}");
    let error = open.merge("feature", false).unwrap_err();
    assert!(matches!(error, Error::GitFailed { .. }), "{error:?}");
}

#[test]
fn integrations_wait_for_another_process_to_release_the_index() {
    let Diverged { repo, .. } = diverged("base\n");
    let open = repo.open();
    let lock = repo.path.join(".git/index.lock");
    let while_locked = |work: &dyn Fn()| {
        std::fs::write(&lock, "").unwrap();
        let lock = lock.clone();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(250));
            std::fs::remove_file(lock).unwrap();
        });
        work();
        release.join().unwrap();
    };
    while_locked(&|| open.merge("feature", true).unwrap());
    let change = repo.commit_file("b.txt", "b\n", "change");
    while_locked(&|| open.revert(&repo.id(&change)).unwrap());
    while_locked(&|| open.cherry_pick(&[repo.id(&change)]).unwrap());
    repo.write("a.txt", "stashed\n");
    let none: [&str; 0] = [];
    while_locked(&|| {
        open.stash_push(None, false, false, &none).unwrap();
    });
    let stash = open.stashes().unwrap().remove(0);
    while_locked(&|| open.stash_pop(0, &stash.id).unwrap());
    assert_eq!(repo.read("a.txt"), "stashed\n");
    repo.git(&["checkout", "-q", "--", "a.txt"]);
    repo.git(&["checkout", "-q", "-b", "topic", "HEAD~1"]);
    repo.commit_file("c.txt", "c\n", "topic");
    while_locked(&|| open.rebase("main").unwrap());
    assert_eq!(repo.parents("HEAD"), [repo.git(&["rev-parse", "main"])]);
}
#[test]
fn merges_the_branch_when_a_tag_has_the_same_name() {
    let Diverged { repo, feature, .. } = diverged("base\n");
    repo.git(&["tag", "feature", "main~1"]);
    repo.git(&["checkout", "-q", "-b", "other"]);
    let open = repo.open();
    open.merge("refs/heads/feature", true).unwrap();
    assert_eq!(repo.parents("HEAD")[1], feature);
    assert_eq!(repo.subject("HEAD"), "Merge branch 'feature' into other");
}

#[test]
fn merge_messages_follow_gits_defaults() {
    let Diverged { repo, .. } = diverged("base\n");
    repo.git(&["tag", "v1", "feature"]);
    repo.git(&["update-ref", "refs/remotes/origin/feature", "feature"]);
    repo.git(&["checkout", "-q", "-b", "other"]);
    let open = repo.open();
    for (source, short) in [
        ("refs/heads/feature", "feature"),
        ("refs/remotes/origin/feature", "origin/feature"),
        ("refs/tags/v1", "v1"),
    ] {
        repo.git(&["merge", "-q", "--no-ff", "--no-edit", short]);
        let expected = repo.subject("HEAD");
        repo.git(&["reset", "-q", "--hard", "HEAD~1"]);
        open.merge(source, true).unwrap();
        assert_eq!(repo.subject("HEAD"), expected);
        repo.git(&["reset", "-q", "--hard", "HEAD~1"]);
    }
    let error = open.merge("refs/heads/gone", false).unwrap_err();
    assert!(matches!(error, Error::GitFailed { .. }), "{error:?}");
}

#[test]
fn notices_when_the_operation_or_the_head_changed() {
    let setup = diverged("feature\n");
    let open = setup.repo.open();
    let started = open.head_state().unwrap();
    open.expect_operation(Operation::None).unwrap();
    assert_conflict(open.merge("refs/heads/feature", false).unwrap_err());
    open.expect_operation(Operation::Merge).unwrap();
    open.expect_head(&started).unwrap();
    setup.repo.git(&["merge", "--abort"]);
    let error = open.expect_operation(Operation::Merge).unwrap_err();
    assert!(
        matches!(
            error,
            Error::OperationChanged {
                expected: Operation::Merge,
                actual: Operation::None,
            }
        ),
        "{error:?}"
    );
    setup.repo.git(&["checkout", "-q", "--detach"]);
    let error = open.expect_head(&started).unwrap_err();
    assert!(
        matches!(&error, Error::HeadChanged { actual, .. } if actual.branch.is_none()),
        "{error:?}"
    );
}

fn with_conflicting_autostash(setting: &str) -> TestRepo {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "base\n", "base");
    repo.commit_file("b.txt", "base\n", "more");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.commit_file("a.txt", "feature\n", "feature change");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_file("c.txt", "main\n", "main change");
    repo.write("a.txt", "local\n");
    repo.git(&["config", setting, "true"]);
    repo
}

fn assert_autostash_conflict(repo: &TestRepo, result: gitrooter_git::Result<()>) {
    let error = result.unwrap_err();
    assert!(
        matches!(&error, Error::AutostashConflict { paths } if paths == &["a.txt"]),
        "{error:?}"
    );
    assert_eq!(operation(&repo.open()), Operation::None);
    assert!(repo.git(&["stash", "list"]).contains("autostash"));
}

#[test]
fn local_changes_that_conflict_after_a_merge_or_rebase_are_reported() {
    let repo = with_conflicting_autostash("merge.autoStash");
    assert_autostash_conflict(&repo, repo.open().merge("feature", false));
    assert_eq!(repo.parents("HEAD").len(), 2);

    let repo = with_conflicting_autostash("rebase.autoStash");
    assert_autostash_conflict(&repo, repo.open().rebase("feature"));
    assert_eq!(repo.parents("HEAD"), [repo.id("feature").to_string()]);

    for (setting, rebase) in [("merge.autoStash", false), ("rebase.autoStash", true)] {
        let repo = with_conflicting_autostash(setting);
        let commit = repo.id("feature");
        let result = repo
            .open()
            .integrate_fetched("origin", "feature", &commit, rebase);
        assert_autostash_conflict(&repo, result);
    }
}

#[test]
fn local_changes_that_conflict_after_finishing_a_merge_are_reported() {
    for continued in [true, false] {
        let repo = with_conflicting_autostash("merge.autoStash");
        repo.git(&["checkout", "-q", "--", "a.txt"]);
        repo.commit_file("b.txt", "main\n", "main change to b");
        repo.git(&["checkout", "-q", "feature"]);
        repo.commit_file("b.txt", "feature\n", "feature change to b");
        repo.git(&["checkout", "-q", "main"]);
        repo.write("a.txt", "local\n");
        let open = repo.open();
        let error = open.merge("feature", false).unwrap_err();
        assert!(matches!(error, Error::Conflict { .. }), "{error:?}");
        open.resolve_with("b.txt", ConflictSide::Ours).unwrap();
        let result = if continued {
            open.continue_operation()
        } else {
            open.commit("merged", false, false).map(|_| ())
        };
        assert_autostash_conflict(&repo, result);
        assert_eq!(repo.parents("HEAD").len(), 2);
    }
}

#[test]
fn local_changes_that_fit_after_a_merge_are_put_back() {
    let repo = with_conflicting_autostash("merge.autoStash");
    repo.write("a.txt", "base\n");
    repo.write("b.txt", "local\n");
    repo.open().merge("feature", false).unwrap();
    assert_eq!(repo.read("b.txt"), "local\n");
}

fn unfinished_patches(args: &[&str]) -> (Diverged, Repository) {
    let setup = diverged("feature\n");
    let repo = &setup.repo;
    repo.git(&["checkout", "-q", "feature"]);
    repo.commit_file("b.txt", "b\n", "second patch");
    repo.git(&["format-patch", "-2", "-o", "patches"]);
    repo.git(&["checkout", "-q", "main"]);
    let mut command = vec!["am", "-q"];
    command.extend(args);
    command.extend([
        "patches/0001-feature-change.patch",
        "patches/0002-second-patch.patch",
    ]);
    assert!(!repo.git_succeeds(&command));
    let open = repo.open();
    assert_eq!(operation(&open), Operation::PatchSeries);
    (setup, open)
}

#[test]
fn patches_are_continued_after_staging() {
    let (setup, open) = unfinished_patches(&[]);
    let error = open.continue_operation().unwrap_err();
    assert!(matches!(error, Error::PatchNotStaged), "{error:?}");
    setup.repo.write("a.txt", "combined\n");
    open.stage_paths(&["a.txt".to_owned()]).unwrap();
    open.continue_operation().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(setup.repo.subject("HEAD"), "second patch");
    assert_eq!(setup.repo.subject("HEAD~1"), "feature change");
    assert_eq!(setup.repo.read("a.txt"), "combined\n");
}

#[test]
fn patches_with_conflicts_are_resolved_like_a_rebase() {
    let (setup, open) = unfinished_patches(&["--3way"]);
    assert_conflict(open.continue_operation().unwrap_err());
    open.resolve_with("a.txt", ConflictSide::Theirs).unwrap();
    open.continue_operation().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(setup.repo.read("a.txt"), "feature\n");
}

#[test]
fn patches_can_be_skipped_or_aborted() {
    let (setup, open) = unfinished_patches(&[]);
    open.skip_commit().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(setup.repo.subject("HEAD"), "second patch");
    assert_eq!(setup.repo.read("a.txt"), "main\n");

    let (setup, open) = unfinished_patches(&[]);
    open.abort_operation().unwrap();
    assert_eq!(operation(&open), Operation::None);
    assert_eq!(setup.repo.head(), setup.main);
}

#[test]
fn a_later_patch_that_does_not_fit_is_reported() {
    let setup = diverged("feature\n");
    let repo = &setup.repo;
    repo.git(&["checkout", "-q", "feature"]);
    repo.commit_file("a.txt", "again\n", "second patch");
    repo.git(&["format-patch", "-2", "-o", "patches"]);
    repo.git(&["checkout", "-q", "main"]);
    assert!(!repo.git_succeeds(&[
        "am",
        "-q",
        "patches/0001-feature-change.patch",
        "patches/0002-second-patch.patch",
    ]));
    let open = repo.open();
    let error = open.skip_commit().unwrap_err();
    assert!(matches!(error, Error::PatchNotApplied), "{error:?}");
    assert_eq!(operation(&open), Operation::PatchSeries);
}
