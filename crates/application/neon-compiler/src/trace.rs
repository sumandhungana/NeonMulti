//! Reporting of stages to the observer.

use std::time::Instant;

use crate::ports::{Event, Observer};

/// Runs stages and tells the observer about them.
#[derive(Clone, Copy)]
pub struct Tracer<'a> {
    observer: &'a dyn Observer,
}

impl<'a> Tracer<'a> {
    /// Creates a tracer that reports to `observer`.
    #[must_use]
    pub const fn new(observer: &'a dyn Observer) -> Self {
        Self { observer }
    }

    /// Reports something that is not supported, which ends the program if it gets there.
    pub fn unsupported(&self, description: &str) {
        self.observer.notify(&Event::Unsupported { description });
    }

    /// Runs one stage and reports its name and duration.
    pub fn stage<T>(&self, name: &'static str, run: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let result = run();
        self.observer.notify(&Event::Stage {
            name,
            duration: start.elapsed(),
        });
        result
    }
}
