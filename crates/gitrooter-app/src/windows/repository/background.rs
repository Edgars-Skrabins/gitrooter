use std::future::Future;

use tokio::runtime::Handle;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::task::{JoinError, JoinHandle};

pub fn spawn_then<T, W, A>(runtime: &Handle, work: W, apply: A)
where
    T: Send + 'static,
    W: FnOnce() -> T + Send + 'static,
    A: FnOnce(T) + 'static,
{
    spawn_result(runtime, work, move |result| match result {
        Ok(value) => apply(value),
        Err(error) => tracing::error!(%error, "background task failed"),
    });
}

pub fn spawn_result<T, W, F>(runtime: &Handle, work: W, finish: F)
where
    T: Send + 'static,
    W: FnOnce() -> T + Send + 'static,
    F: FnOnce(Result<T, JoinError>) + 'static,
{
    let task = runtime.spawn_blocking(work);
    spawn_on_ui(settle(task, finish));
}

pub fn task_failure(error: &JoinError) -> gitrooter_git::Error {
    tracing::error!(%error, "background task failed");
    gitrooter_git::Error::Io(std::io::Error::other(
        "the background task stopped unexpectedly",
    ))
}

pub fn receive_on_ui<T>(mut receiver: UnboundedReceiver<T>, mut handle: impl FnMut(T) + 'static)
where
    T: 'static,
{
    spawn_on_ui(async move {
        while let Some(value) = receiver.recv().await {
            handle(value);
        }
    });
}

async fn settle<T>(task: JoinHandle<T>, finish: impl FnOnce(Result<T, JoinError>)) {
    finish(task.await);
}

fn spawn_on_ui(future: impl Future<Output = ()> + 'static) {
    if let Err(error) = slint::spawn_local(future) {
        tracing::error!(%error, "could not schedule work on the UI thread");
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use tokio::runtime::Builder;

    use super::*;

    #[test]
    fn a_panicking_task_still_finishes() {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let outcome = RefCell::new(None);
        let task = runtime.spawn_blocking(|| -> u32 { panic!("work failed") });
        runtime.block_on(settle(task, |result| {
            *outcome.borrow_mut() = Some(result.map_err(|error| task_failure(&error)));
        }));
        let error = outcome.into_inner().unwrap().unwrap_err();
        assert!(error.to_string().contains("stopped unexpectedly"));
        let task = runtime.spawn_blocking(|| 7);
        let value = RefCell::new(0);
        runtime.block_on(settle(task, |result| *value.borrow_mut() = result.unwrap()));
        assert_eq!(value.into_inner(), 7);
    }
}
