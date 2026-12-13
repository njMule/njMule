// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keeps hashing read loops from saturating a disk by measuring actual read time per volume and inserting proportional
//! pauses. Cached files or fast SSDs read in almost no time and are not artificially slowed down, while slow HDDs or
//! NAS volumes stay within the configured disk load percentage.

use std::collections::HashMap;
use std::io::{self, Read};
use std::path::{Component, Path};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Lowest configurable hashing disk load percentage.
pub const MIN_PERCENT: u32 = 10;
/// Full speed (no pauses inserted).
pub const MAX_PERCENT: u32 = 100;
/// Default hashing disk load percentage (full speed unless the user lowers it).
pub const DEFAULT_PERCENT: u32 = MAX_PERCENT;
/// Read time accumulated before pausing, so individual reads never trigger micro-sleeps.
pub const MIN_BUSY: Duration = Duration::from_millis(20);
/// Upper bound on any single pause, keeping stop requests responsive.
pub const MAX_PAUSE: Duration = Duration::from_secs(2);

const MIN_PAUSE: Duration = Duration::from_millis(1);
const MAX_PAUSE_NS: u64 = 2_000_000_000;

/// Cooperative cancellation signal shared between the engine and a hashing worker so pauses end immediately on
/// shutdown.
#[derive(Clone, Default)]
pub struct StopSignal {
    inner: Arc<(Mutex<bool>, Condvar)>,
}

impl StopSignal {
    pub fn new() -> Self {
        Self::default()
    }

    /// Signals stop and wakes any thread waiting inside [`Self::wait`].
    pub fn stop(&self) {
        let mut stopped = self.inner.0.lock().unwrap_or_else(PoisonError::into_inner);
        *stopped = true;
        self.inner.1.notify_all();
    }

    /// Whether stop has been signaled.
    pub fn is_stopped(&self) -> bool {
        *self.inner.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for up to `duration`, returning `true` immediately if stopped.
    pub fn wait(&self, duration: Duration) -> bool {
        if duration.is_zero() {
            return self.is_stopped();
        }
        let guard = self.inner.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (stopped, _) = self
            .inner
            .1
            .wait_timeout_while(guard, duration, |stopped| !*stopped)
            .unwrap_or_else(PoisonError::into_inner);
        *stopped
    }
}

/// One volume's timeline: concurrent limiters reading the same volume reserve their share of it so two threads do not
/// double the target disk load.
#[derive(Default)]
struct VolumeLedger {
    free_at_ns: u64,
}

impl VolumeLedger {
    fn reserve(&mut self, now_ns: u64, busy_ns: u64, percent: u32) -> u64 {
        let p = u128::from(percent.clamp(1, MAX_PERCENT));
        let span = u128::from(busy_ns).saturating_mul(100).checked_div(p).unwrap_or(0);
        let span = u64::try_from(span).unwrap_or(u64::MAX);
        let start = self.free_at_ns.max(now_ns.saturating_sub(busy_ns));
        let cap = now_ns.saturating_add(MAX_PAUSE_NS);
        self.free_at_ns = start.saturating_add(span).min(cap);
        self.free_at_ns.saturating_sub(now_ns)
    }
}

/// Registry of per-volume ledgers shared across hashing threads.
#[derive(Clone, Default)]
pub struct VolumeLedgers {
    map: Arc<Mutex<HashMap<String, Arc<Mutex<VolumeLedger>>>>>,
}

impl VolumeLedgers {
    pub fn new() -> Self {
        Self::default()
    }

    fn ledger_for(&self, key: &str) -> Arc<Mutex<VolumeLedger>> {
        let mut guard = self.map.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(guard.entry(key.to_owned()).or_default())
    }
}

fn shared_ledgers() -> VolumeLedgers {
    static LEDGERS: OnceLock<VolumeLedgers> = OnceLock::new();
    LEDGERS.get_or_init(VolumeLedgers::new).clone()
}

/// Injectable hooks for deterministic unit tests.
pub struct Hooks {
    pub now_ns: Box<dyn Fn() -> u64 + Send>,
    pub sleep: Box<dyn FnMut(Duration) + Send>,
    pub percent: Box<dyn Fn() -> u32 + Send>,
    pub ledgers: VolumeLedgers,
}

/// Measures blocking read time and inserts proportional pauses to keep disk load within a target percentage.
pub struct DiskLoadLimiter {
    now_ns: Box<dyn Fn() -> u64 + Send>,
    sleep: Box<dyn FnMut(Duration) + Send>,
    percent: Box<dyn Fn() -> u32 + Send>,
    ledgers: VolumeLedgers,
    volume: String,
    ledger: Option<Arc<Mutex<VolumeLedger>>>,
    read_start_ns: u64,
    busy_ns: u64,
    stop: StopSignal,
}

impl DiskLoadLimiter {
    /// Creates a real limiter reading its target percentage from `percent`, sharing volume budgets process-wide, and
    /// waking immediately when `stop` is signaled.
    pub fn new(percent: impl Fn() -> u32 + Send + 'static, stop: StopSignal) -> Self {
        let origin = Instant::now();
        let sleep_stop = stop.clone();
        Self {
            now_ns: Box::new(move || u64::try_from(origin.elapsed().as_nanos()).unwrap_or(u64::MAX)),
            sleep: Box::new(move |duration| {
                sleep_stop.wait(duration);
            }),
            percent: Box::new(percent),
            ledgers: shared_ledgers(),
            volume: String::new(),
            ledger: None,
            read_start_ns: 0,
            busy_ns: 0,
            stop,
        }
    }

    /// Creates a limiter with custom clock, sleep and volume ledgers for tests.
    pub fn with_hooks(hooks: Hooks, stop: StopSignal) -> Self {
        Self {
            now_ns: hooks.now_ns,
            sleep: hooks.sleep,
            percent: hooks.percent,
            ledgers: hooks.ledgers,
            volume: String::new(),
            ledger: None,
            read_start_ns: 0,
            busy_ns: 0,
            stop,
        }
    }

    /// Computes the idle pause that makes `busy` of reading come to `percent` of total time, capped at [`MAX_PAUSE`].
    pub fn pause_duration(busy: Duration, percent: u32) -> Duration {
        if busy.is_zero() || percent >= MAX_PERCENT {
            return Duration::ZERO;
        }
        let p = u128::from(percent.clamp(1, MAX_PERCENT));
        let busy_ns = busy.as_nanos();
        let idle_ns = busy_ns.saturating_mul(100u128.saturating_sub(p)).checked_div(p).unwrap_or(0);
        let capped = u64::try_from(idle_ns).unwrap_or(u64::MAX).min(MAX_PAUSE_NS);
        Duration::from_nanos(capped)
    }

    /// Identifies the storage volume holding `path` so concurrent reads on the same disk share one budget.
    pub fn volume_key(path: &Path) -> String {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if let Ok(meta) = std::fs::metadata(path) {
                return format!("dev:{}", meta.dev());
            }
            if let Some(parent) = path.parent()
                && let Ok(meta) = std::fs::metadata(parent)
            {
                return format!("dev:{}", meta.dev());
            }
        }
        #[cfg(windows)]
        {
            let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
            if let Some(Component::Prefix(prefix)) = resolved.components().next() {
                return prefix.as_os_str().to_string_lossy().to_lowercase();
            }
        }
        #[cfg(not(windows))]
        let _ = Component::RootDir;
        String::new()
    }

    /// Associates subsequent reads with the volume holding `path`.
    pub fn set_file(&mut self, path: &Path) {
        self.set_volume(&Self::volume_key(path));
    }

    /// Associates subsequent reads with the explicit volume key `key` (empty uses an isolated per-limiter budget).
    pub fn set_volume(&mut self, key: &str) {
        if self.volume == key && (self.ledger.is_some() || key.is_empty()) {
            return;
        }
        self.volume.clear();
        self.volume.push_str(key);
        self.ledger = if key.is_empty() { None } else { Some(self.ledgers.ledger_for(key)) };
    }

    /// Marks the beginning of a blocking read.
    pub fn begin_read(&mut self) {
        self.read_start_ns = (self.now_ns)();
    }

    /// Marks the end of a blocking read, sleeping proportionally once accumulated read time reaches [`MIN_BUSY`].
    pub fn end_read(&mut self) {
        let now = (self.now_ns)();
        let elapsed = now.saturating_sub(self.read_start_ns);
        self.busy_ns = self.busy_ns.saturating_add(elapsed);
        let min_busy_ns = u64::try_from(MIN_BUSY.as_nanos()).unwrap_or(u64::MAX);
        if self.busy_ns < min_busy_ns {
            return;
        }
        let busy = self.busy_ns;
        self.busy_ns = 0;
        let percent = (self.percent)();
        if percent >= MAX_PERCENT || self.stop.is_stopped() {
            return;
        }
        let pause = if let Some(ledger) = &self.ledger {
            let mut guard = ledger.lock().unwrap_or_else(PoisonError::into_inner);
            Duration::from_nanos(guard.reserve(now, busy, percent))
        } else {
            Self::pause_duration(Duration::from_nanos(busy), percent)
        };
        if pause >= MIN_PAUSE {
            (self.sleep)(pause);
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.stop.is_stopped()
    }
}

/// [`Read`] wrapper that brackets every read call with [`DiskLoadLimiter::begin_read`] / [`DiskLoadLimiter::end_read`].
pub struct LimitedReader<'a, R> {
    inner: R,
    limiter: &'a mut DiskLoadLimiter,
}

impl<'a, R> LimitedReader<'a, R> {
    pub fn new(inner: R, limiter: &'a mut DiskLoadLimiter) -> Self {
        Self { inner, limiter }
    }
}

impl<R: Read> Read for LimitedReader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.limiter.is_stopped() {
            // Do not return ErrorKind::Interrupted here: std::io::Read::read_exact retries Interrupted in a tight loop.
            return Err(io::Error::other("hashing cancelled"));
        }
        self.limiter.begin_read();
        let result = self.inner.read(buf);
        self.limiter.end_read();
        result
    }
}
