use std::io::{Read, Write};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use crate::cancel::{ChildTree, isolate};
use crate::{CancelFlag, Error, Result};

const POLL_INTERVAL: Duration = Duration::from_millis(20);
const QUIET_AFTER_EXIT: Duration = Duration::from_millis(500);
const LONGEST_AFTER_EXIT: Duration = Duration::from_secs(5);
const CHUNK_BYTES: usize = 64 * 1024;

enum Chunk {
    Output(Vec<u8>),
    Error(Vec<u8>),
    Failed(std::io::Error),
}

pub(crate) fn run_with_input(
    command: Command,
    input: Option<&[u8]>,
    cancel: Option<&CancelFlag>,
) -> Result<Output> {
    let mut errors = Vec::new();
    let output = run_child(command, input, cancel, &mut |chunk| {
        errors.extend_from_slice(chunk);
    })?;
    Ok(Output {
        stderr: errors,
        ..output
    })
}

pub(crate) fn run_child(
    mut command: Command,
    input: Option<&[u8]>,
    cancel: Option<&CancelFlag>,
    on_error_output: &mut dyn FnMut(&[u8]),
) -> Result<Output> {
    let is_cancelled = || cancel.is_some_and(CancelFlag::is_cancelled);
    if is_cancelled() {
        return Err(Error::Cancelled);
    }
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    if cancel.is_some() {
        isolate(&mut command);
    }
    let mut child = command.spawn()?;
    let tree = cancel.map(|_| ChildTree::of(&child));
    if let (Some(mut stdin), Some(input)) = (child.stdin.take(), input) {
        let input = input.to_vec();
        std::thread::spawn(move || stdin.write_all(&input).ok());
    }
    let (sender, chunks) = channel();
    forward(child.stdout.take(), sender.clone(), Chunk::Output);
    forward(child.stderr.take(), sender, Chunk::Error);
    let mut stdout = Vec::new();
    let mut failure = None;
    let mut exited_at: Option<Instant> = None;
    let mut killed = false;
    loop {
        let quiet = match chunks.recv_timeout(POLL_INTERVAL) {
            Ok(Chunk::Output(chunk)) => {
                stdout.extend_from_slice(&chunk);
                false
            }
            Ok(Chunk::Error(chunk)) => {
                on_error_output(&chunk);
                false
            }
            Ok(Chunk::Failed(error)) => {
                failure = Some(error);
                false
            }
            Err(RecvTimeoutError::Timeout) => true,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if exited_at.is_none() && child.try_wait()?.is_some() {
            exited_at = Some(Instant::now());
        }
        if let Some(tree) = &tree
            && exited_at.is_none()
            && !killed
            && is_cancelled()
        {
            tree.kill(&mut child);
            killed = true;
        }
        let after_exit = exited_at.map_or(Duration::ZERO, |time| time.elapsed());
        if after_exit > LONGEST_AFTER_EXIT || (quiet && after_exit > QUIET_AFTER_EXIT) {
            break;
        }
    }
    let status = child.wait()?;
    if !status.success() && is_cancelled() {
        return Err(Error::Cancelled);
    }
    if let Some(error) = failure {
        return Err(error.into());
    }
    Ok(Output {
        status,
        stdout,
        stderr: Vec::new(),
    })
}

fn forward(
    source: Option<impl Read + Send + 'static>,
    sender: Sender<Chunk>,
    kind: fn(Vec<u8>) -> Chunk,
) {
    let Some(mut source) = source else {
        return;
    };
    std::thread::spawn(move || {
        let mut buffer = vec![0; CHUNK_BYTES];
        loop {
            let chunk = match source.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => kind(buffer[..read].to_vec()),
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => Chunk::Failed(error),
            };
            let failed = matches!(chunk, Chunk::Failed(_));
            sender.send(chunk).ok();
            if failed {
                break;
            }
        }
    });
}
