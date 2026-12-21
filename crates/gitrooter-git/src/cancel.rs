use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const POLL_INTERVAL: Duration = Duration::from_millis(20);

#[derive(Debug, Clone, Default)]
pub struct CancelFlag {
    own: Arc<AtomicBool>,
    other: Option<Arc<AtomicBool>>,
}

impl CancelFlag {
    pub fn new() -> CancelFlag {
        CancelFlag::default()
    }

    pub fn or(&self, other: &CancelFlag) -> CancelFlag {
        CancelFlag {
            own: Arc::clone(&self.own),
            other: Some(Arc::clone(&other.own)),
        }
    }

    pub fn cancel(&self) {
        self.own.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.own.load(Ordering::SeqCst)
            || self
                .other
                .as_ref()
                .is_some_and(|other| other.load(Ordering::SeqCst))
    }
}

pub(crate) fn kill_when_cancelled(child: &mut Child, cancel: &CancelFlag, finished: &AtomicBool) {
    #[cfg(windows)]
    let tree = crate::process_tree::ProcessTree::of(child);
    while !finished.load(Ordering::SeqCst) {
        if cancel.is_cancelled() {
            #[cfg(windows)]
            if tree.is_some_and(|tree| tree.kill()) {
                return;
            }
            kill_tree(child);
            return;
        }
        std::thread::park_timeout(POLL_INTERVAL);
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

    #[test]
    fn joined_flags_follow_both_sources() {
        let window = CancelFlag::new();
        let (first, second) = (CancelFlag::new(), CancelFlag::new());
        let (joined, other) = (first.or(&window), second.or(&window));
        first.cancel();
        assert!(joined.is_cancelled());
        assert!(!other.is_cancelled() && !window.is_cancelled());
        window.cancel();
        assert!(other.is_cancelled());
    }
}
