use std::collections::HashSet;

use crate::text::lossy;
use crate::write::split_nul;
use crate::{Error, HttpsCredential, Progress, Repository, Result};

pub(crate) const SUBMODULE_MODE: &str = "160000";

#[derive(Debug)]
pub struct SubmoduleFailure {
    pub path: String,
    pub error: Error,
}

impl Repository {
    pub fn clone_submodules(
        &self,
        credential: Option<&HttpsCredential>,
        mut progress: impl FnMut(Progress),
    ) -> Result<Vec<SubmoduleFailure>> {
        let mut failures = Vec::new();
        for path in self.submodule_paths()? {
            let args = [
                "submodule",
                "update",
                "--init",
                "--recursive",
                "--progress",
                "--",
                &path,
            ];
            let mut report = |update: Progress| {
                progress(Progress {
                    phase: format!("{path}: {}", update.phase),
                    ..update
                });
            };
            match self.transfer(&args, credential, &mut report) {
                Ok(()) => {}
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(error) => failures.push(SubmoduleFailure { path, error }),
            }
        }
        Ok(failures)
    }

    fn submodule_paths(&self) -> Result<Vec<String>> {
        let work_dir = self.work_dir()?;
        if !work_dir.join(".gitmodules").is_file() {
            return Ok(Vec::new());
        }
        let configured = self.cli().output(
            &work_dir,
            [
                "config",
                "-z",
                "-f",
                ".gitmodules",
                "--get-regexp",
                r"^submodule\..*\.path$",
            ],
        )?;
        let configured: HashSet<String> = split_nul(&configured.stdout)
            .iter()
            .filter_map(|entry| Some(entry.split_once('\n')?.1.to_owned()))
            .collect();
        let entries = self.cli().run(&work_dir, ["ls-files", "-s", "-z"])?;
        Ok(entries
            .split(|byte| *byte == 0)
            .map(lossy)
            .filter(|entry| entry.starts_with(SUBMODULE_MODE))
            .filter_map(|entry| Some(entry.split_once('\t')?.1.to_owned()))
            .filter(|path| configured.contains(path))
            .collect())
    }
}
