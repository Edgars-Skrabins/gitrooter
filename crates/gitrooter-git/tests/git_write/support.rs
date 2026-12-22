use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::Command;

use gitrooter_git::{CommitId, GitCli, Repository};
use tempfile::TempDir;

pub struct TestRepo {
    dir: TempDir,
    pub path: PathBuf,
    clock: Cell<i64>,
}

impl TestRepo {
    pub fn new() -> TestRepo {
        let repo = TestRepo::empty();
        repo.git(&["init", "-q", "-b", "main"]);
        repo.configure();
        repo
    }

    pub fn bare() -> TestRepo {
        let repo = TestRepo::empty();
        repo.git(&["init", "-q", "--bare", "-b", "main"]);
        repo.configure();
        repo
    }

    pub fn cloned_from(origin: &TestRepo) -> TestRepo {
        let repo = TestRepo::empty();
        repo.git(&["clone", "-q", &origin.url(), "."]);
        repo.configure();
        repo
    }

    fn empty() -> TestRepo {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("repo");
        std::fs::create_dir_all(&path).unwrap();
        TestRepo {
            dir,
            path,
            clock: Cell::new(1_700_000_000),
        }
    }

    fn configure(&self) {
        let hooks = self.dir.path().join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        for (key, value) in [
            ("user.name", "Test User"),
            ("user.email", "test@example.com"),
            ("core.autocrlf", "false"),
            ("core.hooksPath", hooks.to_str().unwrap()),
            ("commit.gpgsign", "false"),
            ("tag.gpgsign", "false"),
        ] {
            self.git(&["config", key, value]);
        }
    }

    pub fn global_config(&self) -> PathBuf {
        self.dir.path().join("global.gitconfig")
    }

    pub fn sibling(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    pub fn url(&self) -> String {
        file_url(&self.path)
    }

    pub fn cli(&self) -> GitCli {
        GitCli::locate()
            .unwrap()
            .with_env("GIT_CONFIG_GLOBAL", self.global_config())
            .with_env("GIT_CONFIG_NOSYSTEM", "1")
    }

    pub fn open(&self) -> Repository {
        Repository::open_with_cli(&self.path, self.cli()).unwrap()
    }

    pub fn git(&self, args: &[&str]) -> String {
        let output = self.command(args).output().unwrap();
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    pub fn git_succeeds(&self, args: &[&str]) -> bool {
        self.command(args).output().unwrap().status.success()
    }

    fn command(&self, args: &[&str]) -> Command {
        let time = self.clock.get();
        self.clock.set(time + 60);
        let date = format!("{time} +0000");
        let mut command = Command::new("git");
        command
            .current_dir(&self.path)
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.global_config())
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .env("GIT_EDITOR", "true")
            .env("GIT_MERGE_AUTOEDIT", "no")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE");
        command
    }

    pub fn write(&self, path: &str, contents: &str) {
        let full = self.path.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(full, contents).unwrap();
    }

    pub fn write_hook(&self, name: &str, script: &str) {
        let hook = self.dir.path().join("hooks").join(name);
        std::fs::write(&hook, format!("#!/bin/sh\n{script}")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    pub fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.path.join(path)).unwrap()
    }

    pub fn exists(&self, path: &str) -> bool {
        self.path.join(path).exists()
    }

    pub fn staged(&self, path: &str) -> String {
        self.git(&["show", &format!(":{path}")])
    }

    pub fn commit(&self, message: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
        self.head()
    }

    pub fn commit_file(&self, path: &str, contents: &str, message: &str) -> String {
        self.write(path, contents);
        self.commit(message)
    }

    pub fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }

    pub fn id(&self, revision: &str) -> CommitId {
        self.git(&["rev-parse", "--verify", revision])
            .parse()
            .unwrap()
    }

    pub fn subject(&self, revision: &str) -> String {
        self.git(&["log", "-1", "--format=%s", revision])
    }

    pub fn parents(&self, revision: &str) -> Vec<String> {
        self.git(&["log", "-1", "--format=%P", revision])
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    }

    pub fn refs(&self, pattern: &str) -> Vec<String> {
        self.git(&["for-each-ref", "--format=%(refname)", pattern])
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

pub fn with_origin() -> (TestRepo, TestRepo) {
    let origin = TestRepo::bare();
    let repo = TestRepo::new();
    repo.git(&["remote", "add", "origin", &origin.url()]);
    repo.commit_file("a.txt", "base\n", "base");
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    (repo, origin)
}

pub fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if text.starts_with('/') {
        format!("file://{text}")
    } else {
        format!("file:///{text}")
    }
}

pub fn no_progress(_: gitrooter_git::Progress) {}
