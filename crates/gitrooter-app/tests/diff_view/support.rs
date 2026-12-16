use std::path::PathBuf;
use std::process::Command;

use gitrooter_app::diff_view::{DiffLayout, DiffModel};
use gitrooter_git::{DiffRequest, DiffTarget, GitCli, Repository};
use tempfile::TempDir;

pub struct TestRepo {
    dir: TempDir,
    pub path: PathBuf,
}

impl TestRepo {
    pub fn new() -> TestRepo {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("repo");
        std::fs::create_dir_all(&path).unwrap();
        let repo = TestRepo { dir, path };
        repo.git(&["init", "-q", "-b", "main"]);
        let hooks = repo.dir.path().join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        for (key, value) in [
            ("user.name", "Test User"),
            ("user.email", "test@example.com"),
            ("core.autocrlf", "false"),
            ("core.hooksPath", hooks.to_str().unwrap()),
            ("commit.gpgsign", "false"),
        ] {
            repo.git(&["config", key, value]);
        }
        repo
    }

    fn global_config(&self) -> PathBuf {
        self.dir.path().join("global.gitconfig")
    }

    pub fn open(&self) -> Repository {
        let cli = GitCli::locate()
            .unwrap()
            .with_env("GIT_CONFIG_GLOBAL", self.global_config())
            .with_env("GIT_CONFIG_NOSYSTEM", "1");
        Repository::open_with_cli(&self.path, cli).unwrap()
    }

    pub fn git(&self, args: &[&str]) -> String {
        String::from_utf8_lossy(&self.git_bytes(args)).into_owned()
    }

    pub fn git_bytes(&self, args: &[&str]) -> Vec<u8> {
        let output = Command::new("git")
            .current_dir(&self.path)
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.global_config())
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    }

    pub fn write(&self, path: &str, contents: &str) {
        let full = self.path.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(full, contents).unwrap();
    }

    pub fn write_bytes(&self, path: &str, contents: &[u8]) {
        std::fs::write(self.path.join(path), contents).unwrap();
    }

    pub fn read_bytes(&self, path: &str) -> Vec<u8> {
        std::fs::read(self.path.join(path)).unwrap()
    }

    pub fn staged_bytes(&self, path: &str) -> Vec<u8> {
        self.git_bytes(&["show", &format!(":{path}")])
    }

    pub fn commit_bytes(&self, path: &str, contents: &[u8]) {
        self.write_bytes(path, contents);
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "commit"]);
    }

    pub fn read(&self, path: &str) -> String {
        std::fs::read_to_string(self.path.join(path)).unwrap()
    }

    pub fn commit_file(&self, path: &str, contents: &str) {
        self.write(path, contents);
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "commit"]);
    }

    pub fn model(&self, staged: bool) -> DiffModel {
        let request = DiffRequest::new(DiffTarget::WorkingTree { staged });
        DiffModel::new(self.open().diff(&request).unwrap(), DiffLayout::Unified)
    }

    pub fn cached_changes(&self) -> Vec<String> {
        changes(&self.git(&["diff", "--cached", "--no-color"]))
    }

    pub fn unstaged_changes(&self) -> Vec<String> {
        changes(&self.git(&["diff", "--no-color"]))
    }
}

fn changes(output: &str) -> Vec<String> {
    output
        .lines()
        .filter(|line| {
            (line.starts_with('+') && !line.starts_with("+++"))
                || (line.starts_with('-') && !line.starts_with("---"))
        })
        .map(str::to_owned)
        .collect()
}
