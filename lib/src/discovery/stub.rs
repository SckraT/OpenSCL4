//! In-memory platform discovery source for tests.
//!
//! Clients and integration tests substitute the platform adapter with this
//! source: each queued response is returned by one `discover` call, and a held
//! response lets a test cancel or supersede a search before releasing it.

use std::{
    collections::VecDeque,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
};

use async_trait::async_trait;
use tokio::sync::oneshot;

use super::{DiscoveredDevice, DiscoveryError, DiscoverySource};

type StubResult = Result<Vec<DiscoveredDevice>, DiscoveryError>;

enum Response {
    Ready(StubResult),
    Held(oneshot::Receiver<StubResult>),
}

/// Scripted platform discovery source for tests.
#[derive(Default)]
pub struct StubDiscoverySource {
    responses: Mutex<VecDeque<Response>>,
    calls: AtomicUsize,
}

impl StubDiscoverySource {
    /// Creates an empty scripted source. Add responses before searching.
    pub fn new() -> Self {
        Self::default()
    }

    /// Queues one successful discovery response.
    pub fn push_devices(&self, devices: Vec<DiscoveredDevice>) {
        self.push(Response::Ready(Ok(devices)));
    }

    /// Queues one typed discovery failure.
    pub fn push_error(&self, error: DiscoveryError) {
        self.push(Response::Ready(Err(error)));
    }

    /// Queues a response that stays pending until the returned gate is released.
    pub fn push_held(&self) -> StubDiscoveryGate {
        let (sender, receiver) = oneshot::channel();
        self.push(Response::Held(receiver));
        StubDiscoveryGate { sender }
    }

    /// Returns how many times the source was polled.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn push(&self, response: Response) {
        self.responses
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(response);
    }
}

#[async_trait]
impl DiscoverySource for StubDiscoverySource {
    async fn discover(&self) -> StubResult {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let response = self
            .responses
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .unwrap_or(Response::Ready(Err(DiscoveryError::Unavailable)));
        match response {
            Response::Ready(result) => result,
            Response::Held(receiver) => receiver.await.unwrap_or(Err(DiscoveryError::Cancelled)),
        }
    }
}

/// The test handle that releases one held discovery response.
pub struct StubDiscoveryGate {
    sender: oneshot::Sender<StubResult>,
}

impl StubDiscoveryGate {
    /// Releases the pending discovery call with devices. Returns whether the
    /// waiting search was still alive to receive it.
    pub fn release(self, devices: Vec<DiscoveredDevice>) -> bool {
        self.sender.send(Ok(devices)).is_ok()
    }

    /// Releases the pending discovery call with a typed failure.
    pub fn fail(self, error: DiscoveryError) -> bool {
        self.sender.send(Err(error)).is_ok()
    }
}
