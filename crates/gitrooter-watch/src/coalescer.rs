use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::ChangeSet;

pub(crate) const DEBOUNCE: Duration = Duration::from_millis(300);
pub(crate) const MAX_WAIT: Duration = Duration::from_millis(700);

pub(crate) enum Message {
    Changes(ChangeSet),
    Stop,
}

struct Pending {
    changes: ChangeSet,
    first: Instant,
    last: Instant,
}

impl Pending {
    fn deadline(&self) -> Instant {
        (self.last + DEBOUNCE).min(self.first + MAX_WAIT)
    }
}

pub(crate) fn run(receiver: Receiver<Message>, on_change: impl Fn(ChangeSet)) {
    let mut pending: Option<Pending> = None;
    loop {
        let message = match &pending {
            None => receiver.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(pending) => {
                receiver.recv_timeout(pending.deadline().saturating_duration_since(Instant::now()))
            }
        };
        match message {
            Ok(Message::Changes(changes)) => {
                let now = Instant::now();
                match &mut pending {
                    Some(pending) => {
                        pending.changes.merge(changes);
                        pending.last = now;
                    }
                    None => {
                        pending = Some(Pending {
                            changes,
                            first: now,
                            last: now,
                        });
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Some(pending) = pending.take() {
                    on_change(pending.changes);
                }
            }
            Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc::{self, Sender};
    use std::thread;

    use super::*;

    fn start() -> (
        Sender<Message>,
        Receiver<(Instant, ChangeSet)>,
        thread::JoinHandle<()>,
    ) {
        let (sender, receiver) = mpsc::channel();
        let (output, delivered) = mpsc::channel();
        let handle = thread::spawn(move || {
            run(receiver, move |changes| {
                output.send((Instant::now(), changes)).unwrap();
            })
        });
        (sender, delivered, handle)
    }

    fn files(name: &str) -> ChangeSet {
        ChangeSet {
            files_changed: vec![PathBuf::from(name)],
            ..ChangeSet::default()
        }
    }

    #[test]
    fn merges_a_burst_into_one_change_set() {
        let (sender, delivered, handle) = start();
        let started = Instant::now();
        for name in ["a", "b", "a", "c"] {
            sender.send(Message::Changes(files(name))).unwrap();
            thread::sleep(Duration::from_millis(50));
        }
        let (at, changes) = delivered.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(at.duration_since(started) >= Duration::from_millis(450));
        assert_eq!(
            changes.files_changed,
            vec![PathBuf::from("a"), PathBuf::from("b"), PathBuf::from("c")]
        );
        assert!(delivered.recv_timeout(Duration::from_millis(600)).is_err());
        sender.send(Message::Stop).unwrap();
        handle.join().unwrap();
    }

    #[test]
    fn flushes_after_the_maximum_wait_under_continuous_change() {
        let (sender, delivered, handle) = start();
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(1500) {
            sender.send(Message::Changes(files("a"))).unwrap();
            thread::sleep(Duration::from_millis(100));
        }
        let (first, _) = delivered.try_recv().unwrap();
        let elapsed = first.duration_since(started);
        assert!(elapsed >= MAX_WAIT, "{elapsed:?}");
        assert!(elapsed < MAX_WAIT + Duration::from_secs(1), "{elapsed:?}");
        sender.send(Message::Stop).unwrap();
        handle.join().unwrap();
    }

    #[test]
    fn stops_without_delivering_pending_changes() {
        let (sender, delivered, handle) = start();
        sender.send(Message::Changes(files("a"))).unwrap();
        sender.send(Message::Stop).unwrap();
        handle.join().unwrap();
        assert!(delivered.try_recv().is_err());
    }
}
