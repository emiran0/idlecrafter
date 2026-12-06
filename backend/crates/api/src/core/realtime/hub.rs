//! This instance's open sockets. Delivery never waits for a client: each socket has a
//! bounded queue, and a socket whose queue is full is kicked (BACKEND §4).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use tokio::sync::{Notify, mpsc};
use uuid::Uuid;

use super::Frame;
use crate::core::config::WsConfig;

/// Why the hub closed a socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Kick {
    /// Its queue filled up: the client reads too slowly.
    TooSlow = 1,
    /// The server is stopping.
    Shutdown = 2,
}

impl Kick {
    const fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::TooSlow),
            2 => Some(Self::Shutdown),
            _ => None,
        }
    }
}

/// One open socket, as the hub sees it.
pub struct Conn {
    id: u64,
    pub user_id: Uuid,
    tx: mpsc::Sender<Frame>,
    mutes: RwLock<HashSet<Uuid>>,
    kick: AtomicU8,
    kicked: Notify,
}

impl Conn {
    /// Whether this socket's user muted `sender`.
    pub fn has_muted(&self, sender: Uuid) -> bool {
        self.mutes
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&sender)
    }

    fn set_muted(&self, other: Uuid, muted: bool) {
        let mut m = self.mutes.write().unwrap_or_else(PoisonError::into_inner);
        if muted {
            m.insert(other);
        } else {
            m.remove(&other);
        }
    }

    fn kick(&self, why: Kick) {
        if self
            .kick
            .compare_exchange(0, why as u8, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            self.kicked.notify_one();
        }
    }

    /// Resolves once the hub kicks this socket.
    pub async fn kicked(&self) -> Kick {
        loop {
            if let Some(k) = Kick::from_u8(self.kick.load(Ordering::Acquire)) {
                return k;
            }
            self.kicked.notified().await;
        }
    }

    fn deliver(&self, frame: &Frame) {
        match self.tx.try_send(frame.clone()) {
            Ok(()) | Err(mpsc::error::TrySendError::Closed(_)) => {}
            Err(mpsc::error::TrySendError::Full(_)) => self.kick(Kick::TooSlow),
        }
    }
}

/// Why a socket couldn't be registered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Full {
    /// The instance is at `WS_MAX_CONNECTIONS` (or shutting down).
    Server,
    /// The user already has the maximum number of sockets here.
    User,
}

/// A registered socket: its hub entry, the queue to drain, and the guard that unregisters it.
pub struct Registration {
    pub conn: Arc<Conn>,
    pub rx: mpsc::Receiver<Frame>,
    pub guard: Guard,
}

/// Unregisters the socket when dropped.
pub struct Guard {
    hub: Arc<Hub>,
    user: Uuid,
    id: u64,
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.hub.remove(self.user, self.id);
    }
}

pub struct Hub {
    conns: RwLock<HashMap<Uuid, Vec<Arc<Conn>>>>,
    next_id: AtomicU64,
    closing: AtomicBool,
    buffer: usize,
    max_connections: usize,
    max_per_user: usize,
}

impl Hub {
    pub fn new(cfg: &WsConfig) -> Self {
        Self {
            conns: RwLock::default(),
            next_id: AtomicU64::new(1),
            closing: AtomicBool::new(false),
            buffer: cfg.buffer.max(1),
            max_connections: cfg.max_connections,
            max_per_user: cfg.max_per_user,
        }
    }

    pub fn register(
        self: &Arc<Self>,
        user: Uuid,
        mutes: impl IntoIterator<Item = Uuid>,
    ) -> Result<Registration, Full> {
        let (tx, rx) = mpsc::channel(self.buffer);
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let conn = Arc::new(Conn {
            id,
            user_id: user,
            tx,
            mutes: RwLock::new(mutes.into_iter().collect()),
            kick: AtomicU8::new(0),
            kicked: Notify::new(),
        });
        {
            let mut all = self.conns.write().unwrap_or_else(PoisonError::into_inner);
            if self.closing.load(Ordering::Acquire)
                || all.values().map(Vec::len).sum::<usize>() >= self.max_connections
            {
                return Err(Full::Server);
            }
            let mine = all.entry(user).or_default();
            if mine.len() >= self.max_per_user {
                return Err(Full::User);
            }
            mine.push(Arc::clone(&conn));
        }
        Ok(Registration {
            conn,
            rx,
            guard: Guard {
                hub: Arc::clone(self),
                user,
                id,
            },
        })
    }

    fn remove(&self, user: Uuid, id: u64) {
        let mut all = self.conns.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(v) = all.get_mut(&user) {
            v.retain(|c| c.id != id);
            if v.is_empty() {
                all.remove(&user);
            }
        }
    }

    /// Open sockets on this instance.
    pub fn len(&self) -> usize {
        self.conns
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .map(Vec::len)
            .sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// To every socket of `user`.
    pub fn send_to(&self, user: Uuid, frame: &Frame) {
        let all = self.conns.read().unwrap_or_else(PoisonError::into_inner);
        for c in all.get(&user).into_iter().flatten() {
            c.deliver(frame);
        }
    }

    /// To every socket, except those whose user muted `sender`.
    pub fn broadcast_from(&self, sender: Option<Uuid>, frame: &Frame) {
        let all = self.conns.read().unwrap_or_else(PoisonError::into_inner);
        for c in all.values().flatten() {
            if sender.is_some_and(|s| c.has_muted(s)) {
                continue;
            }
            c.deliver(frame);
        }
    }

    /// Updates `user`'s live mute sets on this instance.
    pub fn set_muted(&self, user: Uuid, other: Uuid, muted: bool) {
        let all = self.conns.read().unwrap_or_else(PoisonError::into_inner);
        for c in all.get(&user).into_iter().flatten() {
            c.set_muted(other, muted);
        }
    }

    /// Refuses new sockets and closes the open ones.
    pub fn shutdown(&self) {
        self.closing.store(true, Ordering::Release);
        let all = self.conns.read().unwrap_or_else(PoisonError::into_inner);
        for c in all.values().flatten() {
            c.kick(Kick::Shutdown);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::realtime::frame;

    fn hub(buffer: usize, max: usize) -> Arc<Hub> {
        Arc::new(Hub::new(&WsConfig {
            ping: std::time::Duration::from_secs(25),
            buffer,
            max_connections: max,
            max_per_user: 2,
        }))
    }

    #[tokio::test]
    async fn caps_mutes_and_slow_clients() {
        let hub = hub(2, 3);
        let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
        let mut ra = hub.register(a, [b]).unwrap();
        let _ra2 = hub.register(a, []).unwrap();
        assert_eq!(hub.register(a, []).err(), Some(Full::User));
        let mut rb = hub.register(b, []).unwrap();
        assert_eq!(hub.register(Uuid::now_v7(), []).err(), Some(Full::Server));
        assert_eq!(hub.len(), 3);

        let f = frame("chat.message", Some(1), &serde_json::json!({}));
        hub.broadcast_from(Some(b), &f);
        assert!(ra.rx.try_recv().is_err(), "a muted b");
        assert!(rb.rx.try_recv().is_ok());
        hub.set_muted(a, b, false);
        hub.broadcast_from(Some(b), &f);
        assert!(ra.rx.try_recv().is_ok());

        // b never drains: the third frame overflows its queue of 2.
        for _ in 0..3 {
            hub.send_to(b, &f);
        }
        assert_eq!(rb.conn.kicked().await, Kick::TooSlow);

        drop(rb);
        assert_eq!(hub.len(), 2);
        hub.shutdown();
        assert_eq!(ra.conn.kicked().await, Kick::Shutdown);
        assert_eq!(hub.register(b, []).err(), Some(Full::Server));
        assert!(!hub.is_empty());
    }
}
