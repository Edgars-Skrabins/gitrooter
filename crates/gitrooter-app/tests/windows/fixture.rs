use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use gitrooter_store::StorePaths;
use tempfile::TempDir;

const LONG_FILE_LINES: usize = 200;

pub struct Fixture {
    root: PathBuf,
    _dir: TempDir,
}

impl Fixture {
    pub fn new() -> Fixture {
        let dir = TempDir::new().unwrap();
        let fixture = Fixture {
            root: dunce::canonicalize(dir.path()).unwrap(),
            _dir: dir,
        };
        fs::create_dir_all(fixture.repository()).unwrap();
        fixture.git(&["init", "-q", "-b", "main"]);
        fixture.git(&["config", "user.name", "Dana Smith"]);
        fixture.git(&["config", "user.email", "dana@example.com"]);
        fixture.git(&["config", "core.autocrlf", "false"]);
        fixture.write("notes.txt", "first\nsecond\nthird\n");
        fixture.write("long.txt", &numbered(LONG_FILE_LINES, ""));
        fixture.commit("first commit");
        fixture.write("notes.txt", "first\nchanged in history\nthird\n");
        fixture.commit("second commit");
        fixture.git(&["branch", "feature"]);
        fixture
    }

    pub fn repository(&self) -> PathBuf {
        self.root.join("repo")
    }

    pub fn store(&self) -> StorePaths {
        StorePaths::new(self.root.join("config"), self.root.join("data"))
    }

    pub fn other_repository(&self, name: &str) -> PathBuf {
        run_git(&self.root, &["clone", "-q", "repo", name]);
        self.root.join(name)
    }

    pub fn write(&self, name: &str, contents: &str) {
        let path = self.repository().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    pub fn write_hook(&self, name: &str, contents: &str) {
        let name = format!(".git/hooks/{name}");
        self.write(&name, contents);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let executable = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(self.repository().join(name), executable).unwrap();
        }
    }

    pub fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    pub fn add_commits(&self, count: usize) {
        let start: usize = self.git(&["log", "-1", "--format=%ct"]).parse().unwrap();
        let mut stream = String::from("reset refs/heads/main\nfrom refs/heads/main^0\n");
        for number in 1..=count {
            let subject = format!("change {number}");
            write!(
                stream,
                "commit refs/heads/main\ncommitter Dana Smith <dana@example.com> {} +0000\ndata {}\n{subject}\n",
                start + number,
                subject.len()
            )
            .unwrap();
        }
        let mut child = Command::new("git")
            .args(["fast-import", "--quiet"])
            .current_dir(self.repository())
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        input.write_all(stream.as_bytes()).unwrap();
        drop(input);
        assert!(child.wait().unwrap().success());
    }

    pub fn git(&self, args: &[&str]) -> String {
        run_git(&self.repository(), args)
    }

    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.repository().join(name)).unwrap()
    }

    pub fn try_git(&self, args: &[&str]) {
        Command::new("git")
            .args(args)
            .current_dir(self.repository())
            .output()
            .unwrap();
    }

    pub fn edit_notes(&self) {
        self.write("notes.txt", "first\nedited here\nthird\n");
    }

    pub fn edit_long_file(&self) {
        self.write("long.txt", &numbered(LONG_FILE_LINES, " edited"));
    }

    pub fn stash_notes(&self) {
        self.write("notes.txt", "first\nkept in a stash\nthird\n");
        self.git(&["stash", "push", "-q", "-m", "saved work"]);
    }

    pub fn add_worktree(&self) {
        self.git(&["worktree", "add", "-q", "../agent", "feature"]);
        fs::write(
            self.root.join("agent").join("notes.txt"),
            "first\nwritten by an agent\nthird\n",
        )
        .unwrap();
    }

    pub fn add_worktrees(&self, count: usize) {
        for number in 1..=count {
            let branch = format!("agent-{number}");
            self.git(&[
                "worktree",
                "add",
                "-q",
                "-b",
                &branch,
                &format!("../{branch}"),
            ]);
        }
    }

    pub fn add_remote(&self) {
        let remote = self.root.join("origin.git");
        run_git(
            &self.root,
            &["init", "-q", "--bare", "-b", "main", "origin.git"],
        );
        self.git(&["remote", "add", "origin", &remote.display().to_string()]);
        self.git(&["push", "-q", "-u", "origin", "main"]);
    }

    pub fn push_from_elsewhere(&self, name: &str, contents: &str) {
        run_git(&self.root, &["clone", "-q", "origin.git", "elsewhere"]);
        let clone = self.root.join("elsewhere");
        fs::write(clone.join(name), contents).unwrap();
        run_git(&clone, &["config", "user.name", "Robin Reed"]);
        run_git(&clone, &["config", "user.email", "robin@example.com"]);
        run_git(&clone, &["add", "-A"]);
        run_git(&clone, &["commit", "-q", "-m", "work from elsewhere"]);
        run_git(&clone, &["push", "-q"]);
    }

    pub fn remote_head(&self) -> String {
        run_git(&self.root.join("origin.git"), &["rev-parse", "main"])
    }
}

fn numbered(lines: usize, suffix: &str) -> String {
    (1..=lines)
        .map(|line| format!("line {line}{suffix}\n"))
        .collect()
}

fn run_git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}
