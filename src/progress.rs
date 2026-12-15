use std::io::{self, IsTerminal, Write};

const FRAMES: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
// Carriage return plus "erase entire line", so a redraw never leaves
// characters of a longer previous frame behind.
const CLEAR_LINE: &str = "\r\x1b[2K";

/// Spinner with a running count, drawn on standard error.
///
/// Nothing is drawn unless standard error is a terminal, so redirected or
/// piped output never contains control sequences.
pub struct Progress {
    enabled: bool,
    total: usize,
    done: usize,
    failed: usize,
    frame: usize,
}

impl Progress {
    pub fn new(total: usize) -> Self {
        Self {
            enabled: io::stderr().is_terminal(),
            total,
            done: 0,
            failed: 0,
            frame: 0,
        }
    }

    pub fn record(&mut self, succeeded: bool) {
        self.done += 1;
        if !succeeded {
            self.failed += 1;
        }
    }

    pub fn advance(&mut self) {
        self.frame = (self.frame + 1) % FRAMES.len();
        self.draw();
    }

    pub fn draw(&self) {
        if self.enabled {
            write_stderr(&format!("{CLEAR_LINE}{}", self.status()));
        }
    }

    /// Erases the spinner so that a result line can be printed in its place.
    pub fn clear(&self) {
        if self.enabled {
            write_stderr(CLEAR_LINE);
        }
    }

    fn status(&self) -> String {
        format!(
            "{} {}/{} probed, {} failed",
            FRAMES[self.frame], self.done, self.total, self.failed
        )
    }
}

// The spinner is decoration: a failed write to standard error must not stop
// the probing.
fn write_stderr(text: &str) {
    let mut stderr = io::stderr().lock();
    let _ = stderr.write_all(text.as_bytes());
    let _ = stderr.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(total: usize) -> Progress {
        Progress {
            enabled: false,
            total,
            done: 0,
            failed: 0,
            frame: 0,
        }
    }

    #[test]
    fn status_counts_finished_and_failed_probes() {
        let mut progress = progress(5);
        progress.record(true);
        progress.record(false);
        progress.record(true);
        assert_eq!(progress.status(), "⠋ 3/5 probed, 1 failed");
    }

    #[test]
    fn spinner_frame_cycles() {
        let mut progress = progress(1);
        progress.advance();
        assert!(progress.status().starts_with('⠙'));
        for _ in 0..FRAMES.len() - 1 {
            progress.advance();
        }
        assert!(progress.status().starts_with('⠋'));
    }
}
