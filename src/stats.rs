use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

pub struct Stats {
    inner: Mutex<Session>,
    pub started: Instant,
    sent: AtomicU64,
    received: AtomicU64,
}

#[derive(Default)]
pub struct Session {
    pub active: BTreeMap<u16, usize>,
    pub events: VecDeque<Event>,
}

pub struct Event {
    pub elapsed: Duration,
    pub message: String,
    pub error: bool,
}

impl Default for Stats {
    fn default() -> Self {
        Self {
            inner: Mutex::default(),
            started: Instant::now(),
            sent: AtomicU64::default(),
            received: AtomicU64::default(),
        }
    }
}

impl Stats {
    pub fn session(&self) -> MutexGuard<'_, Session> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn record(&self, message: impl Into<String>, error: bool) {
        let mut session = self.session();
        session.events.truncate(99);
        session.events.push_front(Event {
            elapsed: self.started.elapsed(),
            message: message.into(),
            error,
        });
    }
    pub fn active(&self, dc: u16) -> Connection<'_> {
        *self.session().active.entry(dc).or_default() += 1;
        Connection { stats: self, dc }
    }
    pub fn bytes(&self) -> (u64, u64) {
        (self.sent.load(Relaxed), self.received.load(Relaxed))
    }
    pub fn upload(&self, n: usize) {
        self.sent.fetch_add(n as u64, Relaxed);
    }
    pub fn download(&self, n: usize) {
        self.received.fetch_add(n as u64, Relaxed);
    }
}

pub struct Connection<'a> {
    stats: &'a Stats,
    dc: u16,
}
impl Drop for Connection<'_> {
    fn drop(&mut self) {
        let mut session = self.stats.session();
        if let Some(n) = session.active.get_mut(&self.dc) {
            *n -= 1;
            if *n == 0 {
                session.active.remove(&self.dc);
            }
        }
    }
}

#[test]
fn counters_follow_dropped_sessions_and_events_are_bounded() {
    let stats = Stats::default();
    for i in 0..110 {
        stats.record(i.to_string(), false);
    }
    assert_eq!(stats.session().events.len(), 100);
    assert_eq!(stats.session().events[0].message, "109");
    let a = stats.active(2);
    let b = stats.active(2);
    let c = stats.active(4);
    assert_eq!(stats.session().active[&2], 2);
    drop((a, c));
    assert_eq!(stats.session().active, BTreeMap::from([(2, 1)]));
    drop(b);
    assert!(stats.session().active.is_empty());
}
