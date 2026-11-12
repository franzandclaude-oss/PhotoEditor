//! When to save after a change: once things have been quiet for a moment.

use std::time::{Duration, Instant};

/// Fires once, `delay` after the last [`Debounce::touch`].
#[derive(Clone, Copy, Debug)]
pub struct Debounce {
    delay: Duration,
    last_touch: Option<Instant>,
}

impl Debounce {
    pub fn new(delay: Duration) -> Self {
        Debounce {
            delay,
            last_touch: None,
        }
    }

    /// Something changed at `now`.
    pub fn touch(&mut self, now: Instant) {
        self.last_touch = Some(now);
    }

    /// True once, when `delay` has passed since the last touch.
    pub fn due(&mut self, now: Instant) -> bool {
        let quiet_for = |touched: Instant| now.saturating_duration_since(touched);
        let due = self
            .last_touch
            .is_some_and(|touched| quiet_for(touched) >= self.delay);
        if due {
            self.last_touch = None;
        }
        due
    }

    /// Nothing is waiting to fire any more.
    pub fn clear(&mut self) {
        self.last_touch = None;
    }

    /// A change is waiting for its quiet moment.
    pub fn pending(&self) -> bool {
        self.last_touch.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debounce_fires_once_after_quiet_period() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut debounce = Debounce::new(Duration::from_millis(500));
        assert!(!debounce.due(at(0)), "nothing has changed yet");

        debounce.touch(at(0));
        debounce.touch(at(100));
        debounce.touch(at(200));

        assert!(!debounce.due(at(600)));
        assert!(debounce.pending());
        assert!(debounce.due(at(701)));
        assert!(!debounce.due(at(702)));
        assert!(!debounce.pending());
    }

    #[test]
    fn a_cleared_debounce_does_not_fire() {
        let start = Instant::now();
        let mut debounce = Debounce::new(Duration::from_millis(500));
        debounce.touch(start);
        debounce.clear();
        assert!(!debounce.due(start + Duration::from_secs(5)));
    }
}
