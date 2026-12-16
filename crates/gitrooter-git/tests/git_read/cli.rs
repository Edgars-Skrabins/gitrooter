use gitrooter_git::{Error, GitCli};

use crate::support::TestRepo;

#[test]
fn locates_a_supported_git() {
    let cli = GitCli::locate().unwrap();
    assert!(cli.executable().is_file());
    assert!(cli.version().major >= 2);
    assert_eq!(GitCli::from_executable(cli.executable()).unwrap(), cli);
}

#[test]
fn runs_commands_and_returns_stdout() {
    let repo = TestRepo::new();
    repo.commit_file("a.txt", "a\n", "first");
    let cli = GitCli::locate().unwrap();
    let output = cli.run(&repo.path, ["log", "--format=%s"]).unwrap();
    assert_eq!(String::from_utf8(output).unwrap().trim(), "first");
}

#[test]
fn reports_failures_with_arguments_and_stderr() {
    let repo = TestRepo::new();
    let cli = GitCli::locate().unwrap();
    let error = cli
        .run(&repo.path, ["rev-parse", "missing-ref"])
        .unwrap_err();
    match error {
        Error::GitFailed { args, code, stderr } => {
            assert_eq!(args, vec!["rev-parse", "missing-ref"]);
            assert_ne!(code, Some(0));
            assert!(!stderr.is_empty());
        }
        other => panic!("unexpected error {other:?}"),
    }
}

#[test]
fn rejects_missing_executables() {
    let repo = TestRepo::new();
    let missing = repo.sibling("no-git-here");
    assert!(matches!(
        GitCli::from_executable(&missing),
        Err(Error::GitNotFound)
    ));
}
