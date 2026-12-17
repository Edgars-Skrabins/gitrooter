use std::future::Future;

use tokio::runtime::Handle;
use tokio::sync::mpsc::UnboundedReceiver;

pub fn spawn_then<T, W, A>(runtime: &Handle, work: W, apply: A)
where
    T: Send + 'static,
    W: FnOnce() -> T + Send + 'static,
    A: FnOnce(T) + 'static,
{
    let task = runtime.spawn_blocking(work);
    spawn_on_ui(async move {
        match task.await {
            Ok(value) => apply(value),
            Err(error) => tracing::error!(%error, "background task failed"),
        }
    });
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

fn spawn_on_ui(future: impl Future<Output = ()> + 'static) {
    if let Err(error) = slint::spawn_local(future) {
        tracing::error!(%error, "could not schedule work on the UI thread");
    }
}
