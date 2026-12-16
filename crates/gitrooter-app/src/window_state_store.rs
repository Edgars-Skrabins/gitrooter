use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gitrooter_store::{StorePaths, WindowState, WindowStates};
use slint::{Timer, TimerMode};
use tokio::runtime::Handle;
use uuid::Uuid;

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
                generation: Rc::new(Cell::new(0)),
                written: Arc::new(Mutex::new(0)),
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
    generation: Rc<Cell<u64>>,
    written: Arc<Mutex<u64>>,
}

impl WindowStateWriter {
    fn next_generation(&self) -> u64 {
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        generation
    }

    fn save_in_background(&self, states: WindowStates) {
        let generation = self.next_generation();
        let paths = self.paths.clone();
        let written = Arc::clone(&self.written);
        self.runtime.spawn_blocking(move || {
            write_states(&paths, &written, generation, &states);
        });
    }

    fn save_now(&self, states: WindowStates) {
        let generation = self.next_generation();
        write_states(&self.paths, &self.written, generation, &states);
    }
}

fn write_states(paths: &StorePaths, written: &Mutex<u64>, generation: u64, states: &WindowStates) {
    let mut latest = written.lock().unwrap_or_else(PoisonError::into_inner);
    if generation <= *latest {
        return;
    }
    match states.save(paths) {
        Ok(()) => *latest = generation,
        Err(error) => tracing::warn!(%error, "could not save window state"),
    }
}

#[cfg(test)]
mod tests {
    use gitrooter_store::{WindowPosition, WindowSize};
    use tempfile::TempDir;

    use super::*;

    fn paths(dir: &TempDir) -> StorePaths {
        StorePaths::new(dir.path().join("config"), dir.path().join("data"))
    }

    fn states_with_width(repository: Uuid, width: u32) -> WindowStates {
        let mut state = WindowState::default();
        state.position = Some(WindowPosition { x: 1, y: 2 });
        state.size = Some(WindowSize { width, height: 600 });
        let mut states = WindowStates::default();
        states.set(repository, state);
        states
    }

    fn saved_width(paths: &StorePaths, repository: Uuid) -> Option<u32> {
        let loaded = WindowStates::load(paths).unwrap().value;
        loaded.get(repository)?.size.map(|size| size.width)
    }

    #[test]
    fn newer_generations_are_written() {
        let dir = TempDir::new().unwrap();
        let paths = paths(&dir);
        let written = Mutex::new(0);
        let repository = Uuid::new_v4();
        write_states(&paths, &written, 1, &states_with_width(repository, 800));
        write_states(&paths, &written, 2, &states_with_width(repository, 900));
        assert_eq!(saved_width(&paths, repository), Some(900));
        assert_eq!(*written.lock().unwrap(), 2);
    }

    #[test]
    fn stale_generations_do_not_overwrite_newer_state() {
        let dir = TempDir::new().unwrap();
        let paths = paths(&dir);
        let written = Mutex::new(0);
        let repository = Uuid::new_v4();
        write_states(&paths, &written, 3, &states_with_width(repository, 1200));
        write_states(&paths, &written, 2, &states_with_width(repository, 640));
        assert_eq!(saved_width(&paths, repository), Some(1200));
        assert_eq!(*written.lock().unwrap(), 3);
    }

    #[test]
    fn failed_writes_do_not_advance_the_generation() {
        let dir = TempDir::new().unwrap();
        let blocked = dir.path().join("data").join("window-state.json");
        std::fs::create_dir_all(blocked.join("child")).unwrap();
        let paths = paths(&dir);
        let written = Mutex::new(0);
        write_states(&paths, &written, 1, &WindowStates::default());
        assert_eq!(*written.lock().unwrap(), 0);
    }
}
