//! Д-33: a kernel operation runs on a worker thread under `catch_unwind`
//! and a time limit, so its panic or endless loop never takes the program
//! or the document with it.
//!
//! A thread cannot be killed. An operation that times out or is cancelled
//! is abandoned: it keeps the CPU until it ends, and its result is dropped.
//! That is safe because operations only read their inputs (bodies are
//! cloned in) and touch nothing shared.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::error::{CoreError, ErrorKind, Result};

/// The default time limit of one operation. The user can change it.
pub const DEFAULT_LIMIT: Duration = Duration::from_secs(30);

/// How often a waiting caller checks for cancellation: cancel answers well
/// within the half second the plan allows.
const POLL: Duration = Duration::from_millis(20);

/// Stops an operation from another thread: the Cancel button or Esc.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Runs `operation` on a worker thread. Returns its result, or an error if
/// it panicked, ran past `limit` or `cancel` was set.
pub fn run<T, F>(limit: Duration, cancel: &Cancel, operation: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    let (sender, receiver) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("shapeit-kernel".into())
        .spawn(move || {
            let outcome = catch_unwind(AssertUnwindSafe(operation)).map_err(panic_text);
            // The caller may have stopped waiting; then nobody needs this.
            let _ = sender.send(outcome);
        });
    if let Err(e) = spawned {
        return Err(CoreError::new(
            ErrorKind::Crashed,
            format!("no worker thread: {e}"),
        ));
    }
    let started = Instant::now();
    loop {
        if cancel.is_cancelled() {
            return Err(CoreError::new(ErrorKind::Cancelled, "cancelled"));
        }
        let left = limit.saturating_sub(started.elapsed());
        if left.is_zero() {
            return Err(CoreError::new(
                ErrorKind::TimedOut,
                format!("no result after {} s", limit.as_secs_f64()),
            ));
        }
        match receiver.recv_timeout(left.min(POLL)) {
            Ok(Ok(result)) => return result,
            Ok(Err(panic)) => return Err(CoreError::new(ErrorKind::Crashed, panic)),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(CoreError::new(
                    ErrorKind::Crashed,
                    "the worker thread ended without a result",
                ));
            }
        }
    }
}

/// Runs `operation` with the default limit and no way to cancel it: for
/// tests and the command line.
pub fn run_default<T, F>(operation: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    run(DEFAULT_LIMIT, &Cancel::new(), operation)
}

fn panic_text(panic: Box<dyn std::any::Any + Send>) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic without a message".to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn a_result_comes_back() {
        assert_eq!(run_default(|| Ok(42)).unwrap(), 42);
    }

    #[test]
    fn a_panic_becomes_an_error() {
        let error = run_default::<(), _>(|| panic!("the kernel fell over")).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Crashed);
        assert!(error.detail.contains("the kernel fell over"));
    }

    #[test]
    fn an_endless_loop_times_out() {
        let started = Instant::now();
        let error = run::<(), _>(Duration::from_millis(200), &Cancel::new(), || {
            loop {
                std::thread::sleep(Duration::from_millis(5));
            }
        })
        .unwrap_err();
        assert_eq!(error.kind, ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    /// Plan, Д-33: cancel answers in less than half a second.
    #[test]
    fn cancel_answers_within_half_a_second() {
        let cancel = Cancel::new();
        let from_outside = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            from_outside.cancel();
        });
        let started = Instant::now();
        let error = run::<(), _>(Duration::from_secs(60), &cancel, || {
            loop {
                std::thread::sleep(Duration::from_millis(5));
            }
        })
        .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Cancelled);
        assert!(started.elapsed() < Duration::from_millis(100 + 500));
    }
}
