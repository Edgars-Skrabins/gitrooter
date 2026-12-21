use std::path::Path;

use gitrooter_git::Repository;

const KEEP_BACKUP: &str = "mergetool.keepBackup";
const TERMINAL_TOOLS: [&str; 4] = ["vimdiff", "nvimdiff", "emerge", "vim"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Diff { staged: bool },
    Merge,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolFailure {
    pub message: String,
    pub details: String,
}

impl Tool {
    fn name(self) -> &'static str {
        match self {
            Tool::Diff { .. } => "diff",
            Tool::Merge => "merge",
        }
    }

    fn settings(self) -> &'static [&'static str] {
        match self {
            Tool::Diff { .. } => &["diff.tool", "merge.tool"],
            Tool::Merge => &["merge.tool"],
        }
    }

    fn args(self, path: &str) -> Vec<String> {
        let args: &[&str] = match self {
            Tool::Diff { staged: false } => &["difftool", "--no-prompt", "--"],
            Tool::Diff { staged: true } => &["difftool", "--no-prompt", "--cached", "--"],
            Tool::Merge => &["mergetool", "--no-prompt", "--"],
        };
        args.iter()
            .copied()
            .chain([path])
            .map(str::to_owned)
            .collect()
    }

    fn unavailable(self, configured: Option<&str>) -> Option<ToolFailure> {
        let name = self.name();
        let message = match configured {
            None => format!("No {name} tool is set up in Git."),
            Some(tool) if needs_terminal(tool) => {
                format!("{tool} runs in a terminal, which GitRooter cannot open it in.")
            }
            Some(_) => return None,
        };
        Some(ToolFailure {
            message: format!(
                "{message} Choose one with a window, for example: git config --global {name}.tool vscode"
            ),
            details: String::new(),
        })
    }
}

fn needs_terminal(tool: &str) -> bool {
    TERMINAL_TOOLS.iter().any(|name| tool.starts_with(name))
}

pub fn run_tool(
    repository: &Repository,
    work_dir: &Path,
    tool: Tool,
    path: &str,
) -> Result<(), ToolFailure> {
    let failure = |details: String| ToolFailure {
        message: format!("The {} tool reported a problem.", tool.name()),
        details,
    };
    let cli = repository.cli();
    let setting = |key: &str| {
        cli.config_value(work_dir, key)
            .map_err(|error| failure(error.to_string()))
    };
    let mut configured = None;
    for key in tool.settings() {
        configured = setting(key)?;
        if configured.is_some() {
            break;
        }
    }
    if let Some(unavailable) = tool.unavailable(configured.as_deref()) {
        return Err(unavailable);
    }
    let mut command = cli.command(work_dir);
    if setting(KEEP_BACKUP)?.is_none() {
        command.args(["-c", &format!("{KEEP_BACKUP}=false")]);
    }
    let output = command
        .args(tool.args(path))
        .output()
        .map_err(|error| failure(error.to_string()))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Err(failure(if stderr.is_empty() { stdout } else { stderr }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_tool_arguments() {
        assert_eq!(
            Tool::Diff { staged: false }.args("a b.txt"),
            ["difftool", "--no-prompt", "--", "a b.txt"]
        );
        assert_eq!(
            Tool::Diff { staged: true }.args("a.txt"),
            ["difftool", "--no-prompt", "--cached", "--", "a.txt"]
        );
        assert_eq!(
            Tool::Merge.args("-odd.txt"),
            ["mergetool", "--no-prompt", "--", "-odd.txt"]
        );
    }

    #[test]
    fn missing_and_terminal_tools_are_not_started() {
        let tool = Tool::Diff { staged: false };
        let missing = tool.unavailable(None).unwrap();
        assert!(missing.message.starts_with("No diff tool"));
        assert!(missing.message.contains("diff.tool"));
        assert!(Tool::Merge.unavailable(Some("vimdiff3")).is_some());
        assert!(tool.unavailable(Some("nvimdiff")).is_some());
        assert_eq!(tool.unavailable(Some("vscode")), None);
        assert_eq!(tool.unavailable(Some("gvimdiff")), None);
    }
}
