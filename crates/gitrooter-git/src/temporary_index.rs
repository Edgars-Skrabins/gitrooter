use std::collections::hash_map::RandomState;
use std::fs::{File, OpenOptions};
use std::hash::BuildHasher;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::child_process::run_with_input;
use crate::{Error, GitCli, Repository, Result};

const INDEX_PREFIX: &str = "gitrooter-index-";
const INDEX_SUFFIX: &str = ".lock";
const WITHOUT_HOOKS: [&str; 2] = ["-c", "core.hooksPath=/dev/null"];
const CREATE_ATTEMPTS: usize = 16;

pub(crate) struct TemporaryIndex {
    path: PathBuf,
}

impl TemporaryIndex {
    pub(crate) fn of(repository: &Repository) -> Result<TemporaryIndex> {
        let repo = repository.gix();
        TemporaryIndex::copy_of(&repo.index_path(), repo.git_dir())
    }

    fn copy_of(index: &Path, dir: &Path) -> Result<TemporaryIndex> {
        let (temporary, mut file) = TemporaryIndex::create(dir)?;
        match File::open(index) {
            Ok(mut source) => {
                std::io::copy(&mut source, &mut file)?;
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                drop(file);
                temporary.remove();
            }
            Err(error) => return Err(error.into()),
        }
        Ok(temporary)
    }

    fn create(dir: &Path) -> Result<(TemporaryIndex, File)> {
        let mut last_error = None;
        for _ in 0..CREATE_ATTEMPTS {
            let name = format!(
                "{INDEX_PREFIX}{:016x}{INDEX_SUFFIX}",
                RandomState::new().hash_one(0u8)
            );
            let path = dir.join(name);
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => return Ok((TemporaryIndex { path }, file)),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => last_error = Some(error),
                Err(error) => return Err(error.into()),
            }
        }
        Err(last_error
            .unwrap_or_else(|| ErrorKind::AlreadyExists.into())
            .into())
    }

    pub(crate) fn run<S: AsRef<str>>(
        &self,
        cli: &GitCli,
        dir: &Path,
        args: &[S],
        input: Option<&[u8]>,
    ) -> Result<Vec<u8>> {
        let mut command = cli.command(dir);
        command
            .env("GIT_INDEX_FILE", &self.path)
            .args(WITHOUT_HOOKS)
            .args(args.iter().map(AsRef::as_ref));
        let output = run_with_input(command, input, None)?;
        if output.status.success() {
            return Ok(output.stdout);
        }
        Err(Error::GitFailed {
            args: args.iter().map(|arg| arg.as_ref().to_owned()).collect(),
            code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        })
    }

    fn remove(&self) {
        let _ = std::fs::remove_file(&self.path);
        let mut lock = self.path.clone().into_os_string();
        lock.push(INDEX_SUFFIX);
        let _ = std::fs::remove_file(lock);
    }
}

impl Drop for TemporaryIndex {
    fn drop(&mut self) {
        self.remove();
    }
}
