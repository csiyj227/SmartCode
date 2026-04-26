/// Debounce and throttle utilities for async operations.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A debouncer that delays execution until input stops for a specified duration.
/// Call `trigger()` to signal an event; call `should_fire()` to check if the
/// debounce period has elapsed since the last trigger.
#[derive(Debug, Clone)]
pub struct Debouncer {
    delay: Duration,
    last_trigger: Arc<Mutex<Option<Instant>>>,
}

impl Debouncer {
    /// Create a new debouncer with the given delay.
    pub fn new(delay: Duration) -> Self {
        Self {
            delay,
            last_trigger: Arc::new(Mutex::new(None)),
        }
    }

    /// Signal that an event occurred. Resets the debounce timer.
    pub fn trigger(&self) {
        *self.last_trigger.lock().unwrap() = Some(Instant::now());
    }

    /// Check if enough time has passed since the last trigger to fire.
    /// Returns true (and resets) if the debounce period has elapsed.
    pub fn should_fire(&self) -> bool {
        let mut last = self.last_trigger.lock().unwrap();
        if let Some(t) = *last {
            if t.elapsed() >= self.delay {
                *last = None;
                return true;
            }
        }
        false
    }

    /// Reset the debouncer, clearing any pending trigger.
    pub fn reset(&self) {
        *self.last_trigger.lock().unwrap() = None;
    }

    /// Returns true if there is a pending trigger that hasn't fired yet.
    pub fn is_pending(&self) -> bool {
        self.last_trigger.lock().unwrap().is_some()
    }
}

/// A throttle that limits how frequently an action can execute.
#[derive(Debug, Clone)]
pub struct Throttle {
    interval: Duration,
    last_fire: Arc<Mutex<Option<Instant>>>,
}

impl Throttle {
    /// Create a new throttle with the given minimum interval between firings.
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            last_fire: Arc::new(Mutex::new(None)),
        }
    }

    /// Try to fire. Returns true if the interval has passed (or first call).
    /// Updates the last fire time on success.
    pub fn try_fire(&self) -> bool {
        let mut last = self.last_fire.lock().unwrap();
        let now = Instant::now();
        match *last {
            None => {
                *last = Some(now);
                true
            }
            Some(t) if now.duration_since(t) >= self.interval => {
                *last = Some(now);
                true
            }
            _ => false,
        }
    }

    /// Reset the throttle, allowing the next call to fire immediately.
    pub fn reset(&self) {
        *self.last_fire.lock().unwrap() = None;
    }

    /// Returns the time remaining until the next allowed fire, or zero.
    pub fn remaining(&self) -> Duration {
        let last = self.last_fire.lock().unwrap();
        match *last {
            Some(t) => {
                let elapsed = t.elapsed();
                if elapsed >= self.interval {
                    Duration::ZERO
                } else {
                    self.interval - elapsed
                }
            }
            None => Duration::ZERO,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn test_debouncer_no_trigger() {
        let d = Debouncer::new(Duration::from_millis(10));
        assert!(!d.should_fire());
        assert!(!d.is_pending());
    }

    #[test]
    fn test_debouncer_trigger_and_wait() {
        let d = Debouncer::new(Duration::from_millis(10));
        d.trigger();
        assert!(d.is_pending());
        thread::sleep(Duration::from_millis(20));
        assert!(d.should_fire());
        // After firing, should not fire again
        assert!(!d.should_fire());
    }

    #[test]
    fn test_debouncer_trigger_too_early() {
        let d = Debouncer::new(Duration::from_millis(100));
        d.trigger();
        assert!(!d.should_fire()); // too soon
    }

    #[test]
    fn test_debouncer_reset() {
        let d = Debouncer::new(Duration::from_millis(10));
        d.trigger();
        d.reset();
        assert!(!d.is_pending());
        assert!(!d.should_fire());
    }

    #[test]
    fn test_throttle_first_fires() {
        let t = Throttle::new(Duration::from_millis(100));
        assert!(t.try_fire());
    }

    #[test]
    fn test_throttle_blocks_rapid() {
        let t = Throttle::new(Duration::from_millis(100));
        assert!(t.try_fire());
        assert!(!t.try_fire()); // too soon
    }

    #[test]
    fn test_throttle_fires_after_interval() {
        let t = Throttle::new(Duration::from_millis(10));
        assert!(t.try_fire());
        thread::sleep(Duration::from_millis(20));
        assert!(t.try_fire());
    }

    #[test]
    fn test_throttle_reset() {
        let t = Throttle::new(Duration::from_millis(1000));
        assert!(t.try_fire());
        assert!(!t.try_fire());
        t.reset();
        assert!(t.try_fire());
    }

    #[test]
    fn test_throttle_remaining() {
        let t = Throttle::new(Duration::from_millis(100));
        assert_eq!(t.remaining(), Duration::ZERO);
        t.try_fire();
        assert!(t.remaining() > Duration::ZERO);
    }
}
