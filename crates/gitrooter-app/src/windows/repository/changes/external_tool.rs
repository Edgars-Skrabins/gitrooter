use std::path::Path;

use gitrooter_git::Repository;

pub fn diff_tool_args(path: &str, staged: bool) -> Vec<String> {
    let mut args = vec!["difftool".to_owned(), "--no-prompt".to_owned()];
    if staged {
        args.push("--cached".to_owned());
    }
    args.push("--".to_owned());
    args.push(path.to_owned());
    args
}

pub fn merge_tool_args(path: &str) -> Vec<String> {
    vec![
        "mergetool".to_owned(),
        "--no-prompt".to_owned(),
        "--".to_owned(),
        path.to_owned(),
    ]
}

pub fn run_tool(repository: &Repository, work_dir: &Path, args: &[String]) -> Result<(), String> {
    let output = repository
        .cli()
        .command(work_dir)
        .args(args)
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Err(match (stderr.is_empty(), stdout.is_empty()) {
        (false, _) => stderr,
        (true, false) => stdout,
        (true, true) => format!("git {} exited with {}", args[0], output.status),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_tool_arguments() {
        assert_eq!(
            diff_tool_args("a b.txt", false),
            ["difftool", "--no-prompt", "--", "a b.txt"]
        );
        assert_eq!(
            diff_tool_args("a.txt", true),
            ["difftool", "--no-prompt", "--cached", "--", "a.txt"]
        );
        assert_eq!(
            merge_tool_args("-odd.txt"),
            ["mergetool", "--no-prompt", "--", "-odd.txt"]
        );
    }
}
