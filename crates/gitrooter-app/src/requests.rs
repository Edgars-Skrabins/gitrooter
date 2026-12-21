use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Debug, Clone, Default)]
pub struct Requests {
    latest: Arc<AtomicU64>,
}

#[derive(Debug, Clone)]
pub struct Request {
    number: u64,
    latest: Arc<AtomicU64>,
}

impl Requests {
    pub fn start(&self) -> Request {
        self.outdate();
        self.current()
    }

    pub fn current(&self) -> Request {
        Request {
            number: self.latest.load(Ordering::SeqCst),
            latest: Arc::clone(&self.latest),
        }
    }

    pub fn outdate(&self) {
        self.latest.fetch_add(1, Ordering::SeqCst);
    }

    pub fn any_started(&self) -> bool {
        self.latest.load(Ordering::SeqCst) > 0
    }
}

impl Request {
    pub fn is_latest(&self) -> bool {
        self.latest.load(Ordering::SeqCst) == self.number
    }
}

#[derive(Debug, Clone, Default)]
pub struct OrderedWrites {
    started: Arc<AtomicU64>,
    written: Arc<Mutex<u64>>,
}

pub struct OrderedWrite {
    number: u64,
    written: Arc<Mutex<u64>>,
}

impl OrderedWrites {
    pub fn next(&self) -> OrderedWrite {
        OrderedWrite {
            number: self.started.fetch_add(1, Ordering::SeqCst) + 1,
            written: Arc::clone(&self.written),
        }
    }
}

impl OrderedWrite {
    pub fn run<E>(self, write: impl FnOnce() -> Result<(), E>) -> Result<(), E> {
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if self.number > *written {
            write()?;
            *written = self.number;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn only_the_newest_request_counts() {
        let requests = Requests::default();
        assert!(!requests.any_started());
        let first = requests.start();
        assert!(first.is_latest() && requests.current().is_latest());
        let second = requests.start();
        assert!(!first.is_latest() && second.is_latest());
        requests.outdate();
        assert!(!second.is_latest());
    }

    #[test]
    fn late_writes_do_not_replace_newer_ones() {
        let writes = OrderedWrites::default();
        let saved = RefCell::new(Vec::new());
        let save = |name: &'static str| {
            let saved = &saved;
            move || -> Result<(), ()> {
                saved.borrow_mut().push(name);
                Ok(())
            }
        };
        let (early, late) = (writes.next(), writes.next());
        late.run(save("late")).unwrap();
        early.run(save("early")).unwrap();
        assert_eq!(*saved.borrow(), ["late"]);
    }

    #[test]
    fn a_failed_write_leaves_room_for_an_older_one() {
        let writes = OrderedWrites::default();
        let (early, late) = (writes.next(), writes.next());
        assert_eq!(late.run(|| Err("disk full")), Err("disk full"));
        let saved = RefCell::new(false);
        early
            .run(|| -> Result<(), ()> {
                *saved.borrow_mut() = true;
                Ok(())
            })
            .unwrap();
        assert!(saved.into_inner());
    }
}
