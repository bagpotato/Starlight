//! `sl.net.fetch` off the widget worker: a small pool of fetch threads.
//!
//! The broker authorizes and rate-limits each fetch on the widget thread
//! ([`sl_widgets::Broker::begin_fetch`]) and hands the [`FetchJob`] to this pool, so a slow
//! server only ever occupies a pool thread, never the worker that serves every other widget's
//! storage, settings and UI calls. At most [`PER_INSTANCE`] fetches of one widget instance run
//! at the same time (the rest wait in FIFO order), so one widget cannot take every thread.
//! Results are delivered as host messages for the instance's port.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex};

use sl_widgets::rpc::{ErrorCode, RpcError};
use sl_widgets::{FetchJob, HostMessage, NetIo, SystemClock};

/// Threads in the pool.
pub const POOL_THREADS: usize = 4;
/// Concurrent fetches of one widget instance.
pub const PER_INSTANCE: usize = 2;
/// Queued (not yet running) fetches, all instances together.
pub const MAX_QUEUED: usize = 256;

/// Builds the network transport of one pool thread.
pub type NetFactory = Arc<dyn Fn() -> Box<dyn NetIo + Send> + Send + Sync>;
/// Receives `(card id, message for its port)`.
pub type Deliver = Arc<dyn Fn(String, HostMessage) + Send + Sync>;

#[derive(Default)]
struct State {
    queue: VecDeque<(String, FetchJob)>,
    inflight: HashMap<String, usize>,
    shutdown: bool,
}

type Shared = Arc<(Mutex<State>, Condvar)>;

pub struct FetchPool {
    shared: Shared,
    deliver: Deliver,
}

impl FetchPool {
    pub fn new(threads: usize, net: NetFactory, deliver: Deliver) -> Self {
        let shared: Shared = Arc::default();
        for n in 0..threads.max(1) {
            let (s, f, d) = (shared.clone(), net.clone(), deliver.clone());
            let spawned = std::thread::Builder::new().name(format!("sl-fetch-{n}")).spawn(move || worker(s, f, d));
            if spawned.is_err() {
                tracing::warn!("no se pudo crear un hilo de net.fetch");
            }
        }
        Self { shared, deliver }
    }

    /// Queues a fetch of `card`'s instance. Over the queue limit the call fails at once.
    pub fn submit(&self, card: &str, job: FetchJob) {
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        if st.queue.len() >= MAX_QUEUED {
            drop(st);
            let id = job.call_id;
            (self.deliver)(card.to_owned(), HostMessage::err(id, RpcError::new(ErrorCode::RateLimited, "too many pending requests")));
            return;
        }
        st.queue.push_back((card.to_owned(), job));
        cv.notify_all();
    }

    /// Drops the queued (not yet running) fetches of a closed instance.
    pub fn cancel(&self, card: &str) {
        let (lock, _) = &*self.shared;
        lock.lock().unwrap_or_else(|e| e.into_inner()).queue.retain(|(c, _)| c != card);
    }
}

impl Drop for FetchPool {
    fn drop(&mut self) {
        // Threads finish their current fetch and exit (never joined: a hop may take 15 s).
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
        st.shutdown = true;
        st.queue.clear();
        cv.notify_all();
    }
}

fn worker(shared: Shared, net: NetFactory, deliver: Deliver) {
    let mut io = net();
    let (lock, cv) = &*shared;
    loop {
        let (card, job) = {
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if st.shutdown {
                    return;
                }
                let next = st.queue.iter().position(|(c, _)| st.inflight.get(c).copied().unwrap_or(0) < PER_INSTANCE);
                if let Some(i) = next {
                    let item = st.queue.remove(i).expect("index from position");
                    *st.inflight.entry(item.0.clone()).or_default() += 1;
                    break item;
                }
                st = cv.wait(st).unwrap_or_else(|e| e.into_inner());
            }
        };
        let msg = job.run(io.as_mut(), &SystemClock);
        {
            let mut st = lock.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(n) = st.inflight.get_mut(&card) {
                *n -= 1;
                if *n == 0 {
                    st.inflight.remove(&card);
                }
            }
            cv.notify_all();
            if st.shutdown {
                return;
            }
        }
        deliver(card, msg);
    }
}
