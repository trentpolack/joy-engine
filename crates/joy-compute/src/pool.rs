// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! Reusing GPU buffers and textures: graphs make and drop the same few sizes over and over, and allocating a 4097²
//! field each time is slow.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{
    Arc,
    Mutex,
    MutexGuard,
};

/// Idle resources of type `R`, each filed under what makes it interchangeable with another (a byte size, a format and
/// size).
///
/// Cloning shares the pool. Commands already submitted that read a resource stay valid after it comes back: the queue
/// runs in order, so a later writer can't overtake them. Commands only *recorded* aren't protected; whoever records
/// them keeps the handles until they're submitted.
pub struct Pool<K, R> {
    idle: Arc<Mutex<Idle<K, R>>>,
}

struct Idle<K, R> {
    resources: HashMap<K, Vec<(R, u64)>>,
    bytes: u64,
}

impl<K, R> Clone for Pool<K, R> {
    fn clone(&self) -> Self {
        Pool {
            idle: Arc::clone(&self.idle),
        }
    }
}

impl<K, R> Default for Pool<K, R> {
    fn default() -> Self {
        Pool {
            idle: Arc::new(Mutex::new(Idle {
                resources: HashMap::new(),
                bytes: 0,
            })),
        }
    }
}

impl<K: Clone + Eq + Hash, R> Pool<K, R> {
    /// An idle resource filed under `key` (contents undefined), or one of `bytes` bytes from `create`.
    pub fn acquire(&self, key: K, bytes: u64, create: impl FnOnce() -> R) -> Pooled<K, R> {
        let reused = {
            let mut idle = self.lock();
            let reused = idle.resources.get_mut(&key).and_then(Vec::pop);
            if let Some((_, bytes)) = &reused {
                idle.bytes -= bytes;
            }
            reused
        };
        let resource = reused.map_or_else(create, |(resource, _)| resource);
        Pooled(Arc::new(Lease {
            resource: Some(resource),
            key,
            bytes,
            pool: self.clone(),
        }))
    }

    /// Drop idle resources until they fit `budget` bytes (0 drops them all).
    pub fn trim(&self, budget: u64) {
        let mut idle = self.lock();
        let Idle {
            resources,
            bytes,
        } = &mut *idle;
        for free in resources.values_mut() {
            while *bytes > budget {
                let Some((_, freed)) = free.pop() else { break };
                *bytes -= freed;
            }
        }
        resources.retain(|_, free| !free.is_empty());
    }

    /// Bytes held by idle resources.
    pub fn idle_bytes(&self) -> u64 {
        self.lock().bytes
    }

    fn give_back(&self, key: K, bytes: u64, resource: R) {
        let mut idle = self.lock();
        idle.resources.entry(key).or_default().push((resource, bytes));
        idle.bytes += bytes;
    }

    fn lock(&self) -> MutexGuard<'_, Idle<K, R>> {
        self.idle.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// A resource from a [`Pool`]. Cloning shares it; it goes back when the last handle drops.
pub struct Pooled<K: Clone + Eq + Hash, R>(Arc<Lease<K, R>>);

struct Lease<K: Clone + Eq + Hash, R> {
    /// Taken on drop only.
    resource: Option<R>,
    key: K,
    bytes: u64,
    pool: Pool<K, R>,
}

impl<K: Clone + Eq + Hash, R> Pooled<K, R> {
    /// Whether two handles share one resource.
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl<K: Clone + Eq + Hash, R> Clone for Pooled<K, R> {
    fn clone(&self) -> Self {
        Pooled(Arc::clone(&self.0))
    }
}

impl<K: Clone + Eq + Hash, R> std::ops::Deref for Pooled<K, R> {
    type Target = R;

    fn deref(&self) -> &R {
        self.0.resource.as_ref().expect("held until the last handle drops")
    }
}

impl<K: Clone + Eq + Hash, R> Drop for Lease<K, R> {
    fn drop(&mut self) {
        if let Some(resource) = self.resource.take() {
            self.pool.give_back(self.key.clone(), self.bytes, resource);
        }
    }
}

#[cfg(test)]
#[path = "pool.test.rs"]
mod tests;
