use std::path::Path;

use gitrooter_git::{Error, Identity, Operation};

use crate::support::TestRepo;

fn without_identity(repo: &TestRepo) {
    repo.git(&["config", "--unset", "user.name"]);
    repo.git(&["config", "--unset", "user.email"]);
    repo.git(&["config", "user.useConfigOnly", "true"]);
}

fn diverged() -> TestRepo {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "base");
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.commit_file("b.txt", "b\n", "feature change");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_file("c.txt", "c\n", "main change");
    without_identity(&repo);
    repo
}

fn assert_unknown<T: std::fmt::Debug>(result: Result<T, Error>) {
    assert!(matches!(result, Err(Error::IdentityUnknown)), "{result:?}");
}

#[test]
fn nothing_is_changed_without_a_name_and_email() {
    let repo = diverged();
    let head = repo.head();
    let open = repo.open();
    let main = repo.id("main");
    let feature = repo.id("feature");
    assert_unknown(open.merge("refs/heads/feature", false));
    assert_unknown(open.rebase("feature"));
    assert_unknown(open.cherry_pick(&[feature]));
    assert_unknown(open.revert(&main));
    assert_unknown(open.create_tag("v1", &main, Some("first")));
    assert_eq!(open.info().unwrap().operation, Operation::None);
    assert_eq!(repo.git(&["status", "--porcelain"]), "");
    assert_eq!(repo.head(), head);
    repo.write("a.txt", "edited\n");
    repo.git(&["add", "-A"]);
    assert_unknown(open.commit("edited", false, false));
    assert_eq!(repo.staged("a.txt"), "edited");
}

#[test]
fn fast_forwards_need_no_name_and_email() {
    let repo = diverged();
    let open = repo.open();
    repo.git(&["checkout", "-q", "-B", "behind", "main~1"]);
    open.rebase("main").unwrap();
    assert_eq!(repo.head(), repo.git(&["rev-parse", "main"]));
}

#[test]
fn commits_work_after_the_name_and_email_are_saved() {
    let repo = diverged();
    let open = repo.open();
    assert_eq!(open.global_identity().unwrap(), Identity::default());
    let identity = Identity {
        name: "-Dana \"D\" Smith".to_owned(),
        email: "dana@example.com".to_owned(),
    };
    open.save_global_identity(&identity).unwrap();
    assert_eq!(open.global_identity().unwrap(), identity);
    assert!(repo.global_config().is_file());
    open.merge("refs/heads/feature", false).unwrap();
    assert_eq!(repo.git(&["log", "-1", "--format=%ae"]), "dana@example.com");
}

#[test]
fn a_repository_can_have_its_own_author() {
    let repo = TestRepo::new();
    let open = repo.open();
    let own = Identity {
        name: "Work Dana".to_owned(),
        email: String::new(),
    };
    open.save_own_identity(&own).unwrap();
    assert_eq!(open.own_identity().unwrap(), own);
    open.save_own_identity(&Identity::default()).unwrap();
    open.save_own_identity(&Identity::default()).unwrap();
    assert_eq!(open.own_identity().unwrap(), Identity::default());
}

#[test]
fn an_ssh_command_of_the_user_is_never_replaced() {
    let repo = TestRepo::new();
    let open = repo.open();
    let key = Path::new("/keys/work");
    let command = || repo.git(&["config", "--local", "--default", "", "core.sshCommand"]);
    assert!(open.save_own_ssh_key(Some(key)).unwrap());
    assert!(command().contains("'/keys/work'"));
    assert!(open.configured_programs().unwrap().is_empty());
    assert!(open.save_own_ssh_key(None).unwrap());
    assert_eq!(command().trim(), "");
    repo.git(&["config", "core.sshCommand", "plink -batch"]);
    assert!(!open.save_own_ssh_key(Some(key)).unwrap());
    assert!(!open.save_own_ssh_key(None).unwrap());
    assert_eq!(command().trim(), "plink -batch");
}
