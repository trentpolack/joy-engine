// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Work off the window's thread: a [`Worker`] for builds, which answers the latest request and drops what it replaces,
//! and a [`Job`] for an export.
//!
//! Both post updates the tool picks up each frame.

use joy_engine::node_graph::{
    CancelToken,
    CancelWatch,
};
use std::sync::Arc;
use std::sync::atomic::{
    AtomicUsize,
    Ordering,
};
use std::sync::mpsc::{
    Receiver,
    Sender,
    TryRecvError,
    channel,
};

/// Shader compilation (naga) can use a lot of stack.
const STACK_BYTES: usize = 32 * 1024 * 1024;

/// Something a [`Worker`] is asked to do.
pub trait Request: Send + 'static {
    /// This request and the `newer` one made while it waited, as one.
    fn merge(self, newer: Self) -> Self;
}

/// Where background work posts its updates.
pub struct Reporter<U>(Sender<U>);

impl<U> Reporter<U> {
    /// Post `update`.
    pub fn send(&self, update: U) {
        // Nobody listens once the tool has closed.
        let _ = self.0.send(update);
    }
}

/// A thread that handles requests one at a time. Requests made while it's busy are merged, so bursts of edits cost one
/// build.
pub struct Worker<R, U> {
    requests: Sender<(R, CancelWatch)>,
    updates: Receiver<U>,
    cancel: CancelToken,
    /// Requests posted and not yet handled.
    outstanding: Arc<AtomicUsize>,
}

impl<R: Request, U: Send + 'static> Worker<R, U> {
    /// Start the thread. `handle` runs for each request; it should stop early once its [`CancelWatch`] says so.
    pub fn start(name: &str, mut handle: impl FnMut(R, &CancelWatch, &Reporter<U>) + Send + 'static) -> Self {
        let (requests, incoming) = channel::<(R, CancelWatch)>();
        let (sender, updates) = channel();
        let outstanding = Arc::new(AtomicUsize::new(0));
        let remaining = Arc::clone(&outstanding);
        let reporter = Reporter(sender);
        spawn(name, move || {
            while let Ok((mut request, mut watch)) = incoming.recv() {
                let mut taken = 1;
                while let Ok((newer, newer_watch)) = incoming.try_recv() {
                    request = request.merge(newer);
                    watch = newer_watch;
                    taken += 1;
                }
                handle(request, &watch, &reporter);
                remaining.fetch_sub(taken, Ordering::SeqCst);
            }
        });
        Worker {
            requests,
            updates,
            cancel: CancelToken::default(),
            outstanding,
        }
    }

    /// Ask for `request` in place of whatever is running.
    pub fn restart(&self, request: R) {
        self.post(request, self.cancel.restart());
    }

    /// Ask for `request` after whatever is running.
    pub fn follow(&self, request: R) {
        self.post(request, self.cancel.watch());
    }

    fn post(&self, request: R, watch: CancelWatch) {
        self.outstanding.fetch_add(1, Ordering::SeqCst);
        if self.requests.send((request, watch)).is_err() {
            self.outstanding.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Whether anything is waiting or running.
    pub fn is_busy(&self) -> bool {
        self.outstanding.load(Ordering::SeqCst) > 0
    }

    /// Updates posted since the last call.
    pub fn poll(&self) -> Vec<U> {
        self.updates.try_iter().collect()
    }
}

impl<R, U> Drop for Worker<R, U> {
    fn drop(&mut self) {
        // Stops what's running; the thread ends when the channel closes.
        self.cancel.cancel();
    }
}

enum Message<T> {
    Progress(String),
    Done(T),
}

/// What a [`Job`] has to say.
#[derive(Debug, PartialEq, Eq)]
pub enum JobUpdate<T> {
    Progress(String),
    Done(T),
    /// The job's thread stopped without a result.
    Lost,
}

/// One piece of work on a thread of its own, with progress messages and a result: an export.
pub struct Job<T>(Receiver<Message<T>>);

impl<T: Send + 'static> Job<T> {
    /// Start `work`, which is given a function to report progress with.
    pub fn start(name: &str, work: impl FnOnce(&mut dyn FnMut(&str)) -> T + Send + 'static) -> Self {
        let (sender, messages) = channel();
        spawn(name, move || {
            let reporter = Reporter(sender);
            let result = work(&mut |message| reporter.send(Message::Progress(message.to_owned())));
            reporter.send(Message::Done(result));
        });
        Job(messages)
    }

    /// The newest progress message since the last call, or the result. Drop the job after anything but progress.
    pub fn poll(&self) -> Option<JobUpdate<T>> {
        let mut latest = None;
        loop {
            match self.0.try_recv() {
                Ok(Message::Progress(message)) => latest = Some(JobUpdate::Progress(message)),
                Ok(Message::Done(result)) => return Some(JobUpdate::Done(result)),
                Err(TryRecvError::Empty) => return latest,
                Err(TryRecvError::Disconnected) => return Some(JobUpdate::Lost),
            }
        }
    }
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .name(name.to_owned())
        .stack_size(STACK_BYTES)
        .spawn(work)
        .expect("a background thread starts");
}

#[cfg(test)]
#[path = "background_work.test.rs"]
mod tests;
