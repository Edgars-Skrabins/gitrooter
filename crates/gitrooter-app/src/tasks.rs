use std::future::Future;

use slint::ComponentHandle;
use tokio::runtime::Handle;

pub fn spawn_ui_task<C, T, W, A>(runtime: &Handle, window: slint::Weak<C>, work: W, apply: A)
where
    C: ComponentHandle + 'static,
    T: Send + 'static,
    W: FnOnce() -> T + Send + 'static,
    A: FnOnce(C, T) + Send + 'static,
{
    run_blocking_then(runtime, work, move |value| deliver(window, value, apply));
}

pub fn spawn_ui_future<C, T, F, A>(runtime: &Handle, window: slint::Weak<C>, work: F, apply: A)
where
    C: ComponentHandle + 'static,
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
    A: FnOnce(C, T) + Send + 'static,
{
    run_async_then(runtime, work, move |value| deliver(window, value, apply));
}

fn run_blocking_then<T, W, D>(runtime: &Handle, work: W, deliver: D)
where
    T: Send + 'static,
    W: FnOnce() -> T + Send + 'static,
    D: FnOnce(T) + Send + 'static,
{
    let task = runtime.spawn_blocking(work);
    runtime.spawn(async move {
        match task.await {
            Ok(value) => deliver(value),
            Err(error) => tracing::error!(%error, "background task failed"),
        }
    });
}

fn run_async_then<T, F, D>(runtime: &Handle, work: F, deliver: D)
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
    D: FnOnce(T) + Send + 'static,
{
    let task = runtime.spawn(work);
    runtime.spawn(async move {
        match task.await {
            Ok(value) => deliver(value),
            Err(error) => tracing::error!(%error, "background task failed"),
        }
    });
}

fn deliver<C, T, A>(window: slint::Weak<C>, value: T, apply: A)
where
    C: ComponentHandle + 'static,
    T: Send + 'static,
    A: FnOnce(C, T) + Send + 'static,
{
    if let Err(error) = window.upgrade_in_event_loop(move |window| apply(window, value)) {
        tracing::debug!(%error, "dropped a background result because the event loop is gone");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use tokio::runtime::{Builder, Runtime};

    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(5);

    fn runtime() -> Runtime {
        Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
    }

    #[test]
    fn blocking_work_runs_off_the_calling_thread_and_delivers_its_result() {
        let runtime = runtime();
        let caller = thread::current().id();
        let (sender, receiver) = mpsc::channel();
        run_blocking_then(
            runtime.handle(),
            move || (thread::current().id() != caller, 21 * 2),
            move |value| sender.send(value).unwrap(),
        );
        assert_eq!(receiver.recv_timeout(TIMEOUT).unwrap(), (true, 42));
    }

    #[test]
    fn async_work_delivers_its_result() {
        let runtime = runtime();
        let (sender, receiver) = mpsc::channel();
        run_async_then(
            runtime.handle(),
            async {
                tokio::task::yield_now().await;
                "done"
            },
            move |value| sender.send(value).unwrap(),
        );
        assert_eq!(receiver.recv_timeout(TIMEOUT).unwrap(), "done");
    }

    #[test]
    fn panicking_blocking_work_delivers_nothing() {
        let runtime = runtime();
        let (sender, receiver) = mpsc::channel::<()>();
        run_blocking_then(
            runtime.handle(),
            || panic!("work failed"),
            move |value| sender.send(value).unwrap(),
        );
        assert!(receiver.recv_timeout(TIMEOUT).is_err());
    }

    #[test]
    fn panicking_async_work_delivers_nothing() {
        let runtime = runtime();
        let (sender, receiver) = mpsc::channel::<()>();
        run_async_then(
            runtime.handle(),
            async { panic!("work failed") },
            move |value| sender.send(value).unwrap(),
        );
        assert!(receiver.recv_timeout(TIMEOUT).is_err());
    }
}
