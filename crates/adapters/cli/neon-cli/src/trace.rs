//! Shows the progress of a compilation for `--trace`.

use neon_compiler::ports::{Event, Observer};

/// Prints events to standard error, away from the output of the program.
pub(crate) struct Printer;

impl Observer for Printer {
    fn notify(&self, event: &Event<'_>) {
        match event {
            Event::Language { language, path } => {
                eprintln!(
                    "[neon] {:<9}{} ({})",
                    "language",
                    language.name,
                    path.display()
                );
            }
            Event::Stage { name, duration } => {
                let milliseconds = duration.as_secs_f64() * 1000.0;
                eprintln!("[neon] {name:<9}{milliseconds:.1} ms");
            }
            Event::Unsupported { description } => eprintln!("[neon] {description}"),
            _ => {}
        }
    }
}
