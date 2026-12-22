use std::cell::Cell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use gitrooter_git::Repository;
use tempfile::TempDir;

pub struct TestRepo {
    dir: TempDir,
    pub path: PathBuf,
    clock: Cell<i64>,
}

impl TestRepo {
    pub fn new() -> TestRepo {
        let repo = TestRepo::empty();
        repo.init(&repo.path, &[]);
        repo
    }

    pub fn bare() -> TestRepo {
        let repo = TestRepo::empty();
        repo.init(&repo.path, &["--bare"]);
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

    fn init(&self, path: &Path, extra: &[&str]) {
        let mut args = vec!["init", "-q", "-b", "main"];
        args.extend_from_slice(extra);
        self.git_in(path, &args);
        for (key, value) in [
            ("user.name", "Test User"),
            ("user.email", "test@example.com"),
            ("core.autocrlf", "false"),
            ("commit.gpgsign", "false"),
            ("tag.gpgsign", "false"),
        ] {
            self.git_in(path, &["config", key, value]);
        }
    }

    pub fn sibling(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    pub fn open(&self) -> Repository {
        Repository::open(&self.path).unwrap()
    }

    pub fn set_clock(&self, seconds: i64) {
        self.clock.set(seconds);
    }

    pub fn git(&self, args: &[&str]) -> String {
        self.git_in(&self.path, args)
    }

    pub fn git_in(&self, dir: &Path, args: &[&str]) -> String {
        let output = self.command(dir, args).output().unwrap();
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    pub fn git_with_input(&self, args: &[&str], input: &[u8]) {
        let mut child = self
            .command(&self.path, args)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        assert!(child.wait().unwrap().success(), "git {}", args.join(" "));
    }

    pub fn git_allow_failure(&self, args: &[&str]) {
        self.command(&self.path, args).output().unwrap();
    }

    fn command(&self, dir: &Path, args: &[&str]) -> Command {
        let time = self.clock.get();
        self.clock.set(time + 60);
        let date = format!("{time} +0000");
        let mut command = Command::new("git");
        command
            .current_dir(dir)
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                self.dir.path().join("global.gitconfig"),
            )
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .env("GIT_EDITOR", "true")
            .env("GIT_MERGE_AUTOEDIT", "no")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE");
        command
    }

    pub fn write(&self, path: &str, contents: &str) {
        self.write_bytes(path, contents.as_bytes());
    }

    pub fn write_bytes(&self, path: &str, contents: &[u8]) {
        let full = self.path.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(full, contents).unwrap();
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

    pub fn add_worktree(&self, name: &str, args: &[&str]) -> PathBuf {
        let path = self.sibling(name);
        let mut full = vec!["worktree", "add", "-q"];
        full.extend_from_slice(args);
        let path_text = path.to_string_lossy().into_owned();
        full.push(&path_text);
        self.git(&full);
        path
    }
}

pub fn same_path(left: &Path, right: &Path) -> bool {
    std::fs::canonicalize(left).unwrap() == std::fs::canonicalize(right).unwrap()
}
