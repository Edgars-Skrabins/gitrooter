use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const POLL_INTERVAL: Duration = Duration::from_millis(20);

#[derive(Debug, Clone, Default)]
pub struct CancelFlag(Arc<AtomicBool>);

impl CancelFlag {
    pub fn new() -> CancelFlag {
        CancelFlag::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

pub(crate) fn kill_when_cancelled(child: &mut Child, cancel: &CancelFlag, finished: &AtomicBool) {
    while !finished.load(Ordering::SeqCst) {
        if cancel.is_cancelled() {
            kill_tree(child);
            return;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

#[cfg(windows)]
pub(crate) fn isolate(_command: &mut Command) {}

#[cfg(not(windows))]
pub(crate) fn isolate(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

#[cfg(windows)]
fn kill_tree(child: &mut Child) {
    let mut command = Command::new("taskkill");
    command.args(["/T", "/F", "/PID", &child.id().to_string()]);
    crate::cli::hide_console_window(&mut command);
    run_quietly(command);
    child.kill().ok();
}

#[cfg(not(windows))]
fn kill_tree(child: &mut Child) {
    let mut command = Command::new("kill");
    command.args(["-KILL", "--", &format!("-{}", child.id())]);
    run_quietly(command);
    child.kill().ok();
}

fn run_quietly(mut command: Command) {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_share_the_flag() {
        let flag = CancelFlag::new();
        let other = flag.clone();
        assert!(!other.is_cancelled());
        flag.cancel();
        assert!(other.is_cancelled());
    }
}
