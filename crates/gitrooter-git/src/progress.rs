use std::process::{Command, Output};

use crate::child_process::run_child;
use crate::text::lossy;
use crate::{CancelFlag, Result};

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
    command: Command,
    cancel: Option<&CancelFlag>,
    progress: &mut dyn FnMut(Progress),
) -> Result<Output> {
    let mut lines = ProgressLines::default();
    let output = run_child(command, None, cancel, &mut |chunk| {
        lines.read(chunk, progress);
    })?;
    Ok(Output {
        stderr: lines.finish(progress),
        ..output
    })
}

#[derive(Default)]
struct ProgressLines {
    line: Vec<u8>,
    kept: Vec<u8>,
}

impl ProgressLines {
    fn read(&mut self, chunk: &[u8], progress: &mut dyn FnMut(Progress)) {
        for byte in chunk {
            if matches!(byte, b'\r' | b'\n') {
                self.finish_line(progress);
            } else {
                self.line.push(*byte);
            }
        }
    }

    fn finish(mut self, progress: &mut dyn FnMut(Progress)) -> Vec<u8> {
        self.finish_line(progress);
        self.kept
    }

    fn finish_line(&mut self, progress: &mut dyn FnMut(Progress)) {
        if self.line.is_empty() {
            return;
        }
        let text = lossy(&self.line);
        self.line.clear();
        match Progress::parse(&text) {
            Some(update) => progress(update),
            None => {
                self.kept.extend_from_slice(text.as_bytes());
                self.kept.push(b'\n');
            }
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
        let chunks = [
            b"Cloning into 'repo'...\nReceiving obj".as_slice(),
            b"ects:  50% (1/2)\rReceiving objects: 100% (2/2), done.\nfatal: something\n",
        ];
        let mut updates = Vec::new();
        let mut lines = ProgressLines::default();
        for chunk in chunks {
            lines.read(chunk, &mut |progress| updates.push(progress));
        }
        let kept = lines.finish(&mut |progress| updates.push(progress));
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
