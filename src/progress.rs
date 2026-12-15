use std::io::Write;

const FRAMES: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
// Carriage return plus "erase entire line", so a redraw never leaves
// characters of a longer previous frame behind.
const CLEAR_LINE: &str = "\r\x1b[2K";

/// Spinner with a running count, drawn on one terminal line.
///
/// When constructed with `enabled = false` nothing is ever written, so a
/// redirected or piped stream never receives control sequences.
pub struct Progress<W: Write> {
    writer: W,
    enabled: bool,
    total: usize,
    done: usize,
    failed: usize,
    frame: usize,
}

impl<W: Write> Progress<W> {
    pub fn new(writer: W, enabled: bool, total: usize) -> Self {
        Self {
            writer,
            enabled,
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

    /// Moves the spinner to its next frame and redraws the line.
    pub fn advance(&mut self) {
        self.frame = (self.frame + 1) % FRAMES.len();
        self.draw();
    }

    pub fn draw(&mut self) {
        let line = format!(
            "{CLEAR_LINE}{} {}/{} probed, {} failed",
            FRAMES[self.frame], self.done, self.total, self.failed
        );
        self.write(&line);
    }

    /// Erases the spinner so that a result line can be printed in its place.
    pub fn clear(&mut self) {
        self.write(CLEAR_LINE);
    }

    // The spinner is decoration: a failed write must not stop the probing.
    fn write(&mut self, text: &str) {
        if self.enabled {
            let _ = self.writer.write_all(text.as_bytes());
            let _ = self.writer.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `actions` on a progress display and returns everything it wrote.
    fn written(
        enabled: bool,
        total: usize,
        actions: impl FnOnce(&mut Progress<&mut Vec<u8>>),
    ) -> String {
        let mut buffer = Vec::new();
        let mut progress = Progress::new(&mut buffer, enabled, total);
        actions(&mut progress);
        String::from_utf8(buffer).unwrap()
    }

    #[test]
    fn draws_counts_of_finished_and_failed_probes() {
        let output = written(true, 5, |progress| {
            progress.record(true);
            progress.record(false);
            progress.record(true);
            progress.draw();
        });

        assert_eq!(output, "\r\x1b[2K⠋ 3/5 probed, 1 failed");
    }

    #[test]
    fn each_advance_redraws_with_the_next_spinner_frame() {
        let output = written(true, 1, |progress| {
            progress.advance();
            progress.advance();
        });

        assert_eq!(
            output,
            "\r\x1b[2K⠙ 0/1 probed, 0 failed\r\x1b[2K⠹ 0/1 probed, 0 failed"
        );
    }

    #[test]
    fn spinner_returns_to_the_first_frame_after_a_full_cycle() {
        let output = written(true, 1, |progress| {
            for _ in 0..10 {
                progress.advance();
            }
        });

        assert!(output.ends_with("\r\x1b[2K⠋ 0/1 probed, 0 failed"));
    }

    #[test]
    fn clear_erases_the_line() {
        let output = written(true, 1, |progress| progress.clear());

        assert_eq!(output, "\r\x1b[2K");
    }

    #[test]
    fn writes_nothing_when_disabled() {
        let output = written(false, 3, |progress| {
            progress.record(true);
            progress.draw();
            progress.advance();
            progress.clear();
        });

        assert_eq!(output, "");
    }
}
