use std::io::Read;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::cancel::{isolate, kill_when_cancelled};
use crate::text::lossy;
use crate::{CancelFlag, Error, Result};

const REMOTE_PREFIX: &str = "remote:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub phase: String,
    pub percent: u8,
    pub message: String,
}

impl Progress {
    pub fn parse(line: &str) -> Option<Progress> {
        let line = line.trim();
        let message = line.strip_prefix(REMOTE_PREFIX).unwrap_or(line).trim();
        let (phase, rest) = message.split_once(':')?;
        let rest = rest.trim_start();
        let digits = rest.find('%')?;
        let percent = rest[..digits].parse::<u8>().ok()?;
        Some(Progress {
            phase: phase.trim().to_owned(),
            percent: percent.min(100),
            message: message.to_owned(),
        })
    }
}

pub(crate) fn run_streaming(
    mut command: Command,
    cancel: Option<&CancelFlag>,
    progress: &mut dyn FnMut(Progress),
) -> Result<Output> {
    if cancel.is_some_and(CancelFlag::is_cancelled) {
        return Err(Error::Cancelled);
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    if cancel.is_some() {
        isolate(&mut command);
    }
    let mut child = command.spawn()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let finished = AtomicBool::new(false);
    let (stdout, stderr) = std::thread::scope(|scope| {
        let killer = cancel.map(|cancel| {
            let child = &mut child;
            let finished = &finished;
            scope.spawn(move || kill_when_cancelled(child, cancel, finished))
        });
        let reader = scope.spawn(move || {
            let mut buffer = Vec::new();
            if let Some(mut stdout) = stdout {
                stdout.read_to_end(&mut buffer)?;
            }
            Ok::<_, std::io::Error>(buffer)
        });
        let stderr = match stderr {
            Some(stderr) => read_progress(stderr, progress),
            None => Ok(Vec::new()),
        };
        let stdout = reader
            .join()
            .unwrap_or_else(|_| Err(std::io::Error::other("stdout reader panicked")));
        finished.store(true, Ordering::SeqCst);
        if let Some(killer) = killer {
            killer.thread().unpark();
        }
        (stdout, stderr)
    });
    let status = child.wait()?;
    if !status.success() && cancel.is_some_and(CancelFlag::is_cancelled) {
        return Err(Error::Cancelled);
    }
    Ok(Output {
        status,
        stdout: stdout?,
        stderr: stderr?,
    })
}

fn read_progress(
    mut stderr: impl Read,
    progress: &mut dyn FnMut(Progress),
) -> std::io::Result<Vec<u8>> {
    let mut kept = Vec::new();
    let mut line = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let read = stderr.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        for byte in &buffer[..read] {
            if matches!(byte, b'\r' | b'\n') {
                finish_line(&mut line, progress, &mut kept);
            } else {
                line.push(*byte);
            }
        }
    }
    finish_line(&mut line, progress, &mut kept);
    Ok(kept)
}

fn finish_line(line: &mut Vec<u8>, progress: &mut dyn FnMut(Progress), kept: &mut Vec<u8>) {
    if line.is_empty() {
        return;
    }
    let text = lossy(line);
    line.clear();
    match Progress::parse(&text) {
        Some(update) => progress(update),
        None => {
            kept.extend_from_slice(text.as_bytes());
            kept.push(b'\n');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_local_progress() {
        assert_eq!(
            Progress::parse("Receiving objects:  45% (450/1000), 1.20 MiB | 1.00 MiB/s"),
            Some(Progress {
                phase: "Receiving objects".to_owned(),
                percent: 45,
                message: "Receiving objects:  45% (450/1000), 1.20 MiB | 1.00 MiB/s".to_owned(),
            })
        );
    }

    #[test]
    fn parses_remote_progress() {
        let progress = Progress::parse("remote: Counting objects: 100% (3/3), done.").unwrap();
        assert_eq!(progress.phase, "Counting objects");
        assert_eq!(progress.percent, 100);
        assert_eq!(progress.message, "Counting objects: 100% (3/3), done.");
    }

    #[test]
    fn ignores_lines_without_a_percentage() {
        assert_eq!(Progress::parse("Cloning into 'repo'..."), None);
        assert_eq!(
            Progress::parse("remote: Enumerating objects: 5, done."),
            None
        );
        assert_eq!(Progress::parse("error: failed to push some refs"), None);
        assert_eq!(Progress::parse(""), None);
    }

    #[test]
    fn splits_carriage_return_updates_and_keeps_other_lines() {
        let stderr = b"Cloning into 'repo'...\nReceiving objects:  50% (1/2)\rReceiving objects: 100% (2/2), done.\nfatal: something\n";
        let mut updates = Vec::new();
        let kept = read_progress(&stderr[..], &mut |progress| updates.push(progress)).unwrap();
        assert_eq!(
            updates
                .iter()
                .map(|progress| (progress.phase.as_str(), progress.percent))
                .collect::<Vec<_>>(),
            [("Receiving objects", 50), ("Receiving objects", 100)]
        );
        assert_eq!(
            String::from_utf8(kept).unwrap(),
            "Cloning into 'repo'...\nfatal: something\n"
        );
    }
}
