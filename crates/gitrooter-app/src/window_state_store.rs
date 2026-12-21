use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gitrooter_store::{StorePaths, WindowState, WindowStates};
use slint::{Timer, TimerMode};
use tokio::runtime::Handle;
use uuid::Uuid;

use crate::requests::{OrderedWrite, OrderedWrites};

const SAVE_DELAY: Duration = Duration::from_millis(500);

pub struct WindowStateStore {
    states: Rc<RefCell<WindowStates>>,
    writer: WindowStateWriter,
    timer: Timer,
}

impl WindowStateStore {
    pub fn new(states: WindowStates, paths: StorePaths, runtime: Handle) -> Self {
        Self {
            states: Rc::new(RefCell::new(states)),
            writer: WindowStateWriter {
                paths,
                runtime,
                writes: OrderedWrites::default(),
            },
            timer: Timer::default(),
        }
    }

    pub fn get(&self, repository: Uuid) -> WindowState {
        self.states
            .borrow()
            .get(repository)
            .cloned()
            .unwrap_or_default()
    }

    pub fn update(&self, repository: Uuid, change: impl FnOnce(&mut WindowState)) {
        let mut state = self.get(repository);
        change(&mut state);
        self.states.borrow_mut().set(repository, state);
        self.schedule_save();
    }

    pub fn flush(&self) {
        if !self.timer.running() {
            return;
        }
        self.timer.stop();
        self.writer.save_now(self.states.borrow().clone());
    }

    fn schedule_save(&self) {
        let states = Rc::clone(&self.states);
        let writer = self.writer.clone();
        self.timer
            .start(TimerMode::SingleShot, SAVE_DELAY, move || {
                writer.save_in_background(states.borrow().clone());
            });
    }
}

#[derive(Clone)]
struct WindowStateWriter {
    paths: StorePaths,
    runtime: Handle,
    writes: OrderedWrites,
}

impl WindowStateWriter {
    fn save_in_background(&self, states: WindowStates) {
        let write = self.writes.next();
        let paths = self.paths.clone();
        self.runtime
            .spawn_blocking(move || write_states(&paths, write, &states));
    }

    fn save_now(&self, states: WindowStates) {
        write_states(&self.paths, self.writes.next(), &states);
    }
}

fn write_states(paths: &StorePaths, write: OrderedWrite, states: &WindowStates) {
    if let Err(error) = write.run(|| states.save(paths)) {
        tracing::warn!(%error, "could not save window state");
    }
}
