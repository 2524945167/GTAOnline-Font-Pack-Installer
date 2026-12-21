//! SSE event fan-out and idle-exit tracking for browser mode.

use std::{
    convert::Infallible,
    pin::Pin,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};

use app::backend::Backend;
use axum::response::sse::Event;
use futures_core::Stream;
use tokio::{
    sync::{Notify, mpsc},
    task::JoinHandle,
};

const CHANNEL_CAPACITY: usize = 256;
const BUSY_POLL: Duration = Duration::from_secs(1);

pub struct EventHub {
    subscribers: Mutex<Vec<mpsc::Sender<(String, String)>>>,
    active: AtomicUsize,
    idle_timeout: Option<Duration>,
    shutdown: Arc<Notify>,
    idle_task: Mutex<Option<JoinHandle<()>>>,
    backend: Mutex<Option<Weak<Backend>>>,
}

impl EventHub {
    pub fn new(idle_timeout: Option<Duration>, shutdown: Arc<Notify>) -> Arc<Self> {
        Arc::new(Self {
            subscribers: Mutex::default(),
            active: AtomicUsize::new(0),
            idle_timeout,
            shutdown,
            idle_task: Mutex::default(),
            backend: Mutex::default(),
        })
    }

    pub fn attach_backend(&self, backend: &Arc<Backend>) {
        let mut slot = self
            .backend
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot = Some(Arc::downgrade(backend));
    }

    pub fn emit(&self, event: &str, payload: String) {
        let mut subs = self
            .subscribers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        subs.retain(|tx| !tx.is_closed());
        for tx in subs.iter() {
            let _ = tx.try_send((event.to_owned(), payload.clone()));
        }
    }

    pub fn subscribe(self: &Arc<Self>) -> EventStream {
        let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
        self.subscribers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(tx);
        self.on_connect();
        EventStream {
            rx,
            _guard: ConnectionGuard {
                hub: Arc::clone(self),
            },
        }
    }

    fn on_connect(&self) {
        self.active.fetch_add(1, Ordering::SeqCst);
        if let Some(handle) = self
            .idle_task
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            handle.abort();
        }
    }

    fn on_disconnect(self: &Arc<Self>) {
        let prev = self.active.fetch_sub(1, Ordering::SeqCst);
        let Some(timeout) = self.idle_timeout else {
            return;
        };
        if prev != 1 {
            return;
        }
        let hub = Arc::clone(self);
        let handle = tokio::spawn(async move {
            tokio::time::sleep(timeout).await;
            while hub.active.load(Ordering::SeqCst) == 0 && hub.is_backend_busy() {
                tokio::time::sleep(BUSY_POLL).await;
            }
            if hub.active.load(Ordering::SeqCst) == 0 {
                hub.shutdown.notify_waiters();
            }
        });
        let mut slot = self
            .idle_task
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(old) = slot.replace(handle) {
            old.abort();
        }
    }

    fn is_backend_busy(&self) -> bool {
        let weak = self
            .backend
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        weak.and_then(|w| w.upgrade()).is_some_and(|b| b.busy())
    }
}

struct ConnectionGuard {
    hub: Arc<EventHub>,
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.hub.on_disconnect();
    }
}

pub struct EventStream {
    rx: mpsc::Receiver<(String, String)>,
    _guard: ConnectionGuard,
}

impl Stream for EventStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some((name, data))) => {
                Poll::Ready(Some(Ok(Event::default().event(name).data(data))))
            }
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn idle_shutdown_cancels_on_reconnect_then_fires_when_empty() {
        let shutdown = Arc::new(Notify::new());
        let hub = EventHub::new(Some(Duration::from_millis(120)), Arc::clone(&shutdown));

        let s1 = hub.subscribe();
        drop(s1);
        tokio::time::sleep(Duration::from_millis(50)).await;

        let s2 = hub.subscribe();
        tokio::time::sleep(Duration::from_millis(120)).await;
        // Reconnecting before the deadline cancels shutdown.
        let fired = tokio::time::timeout(Duration::from_millis(30), shutdown.notified()).await;
        assert!(fired.is_err());

        drop(s2);
        let fired = tokio::time::timeout(Duration::from_millis(300), shutdown.notified()).await;
        assert!(fired.is_ok());
    }
}
