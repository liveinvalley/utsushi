//! How long a key takes from the client to a window of the session: the client types
//! the time, and the window reads it. Both clocks have to agree.

/// The keysyms, and also the virtual keys, of one time: a space, and four digits of
/// milliseconds.
pub fn keys(ms: u32) -> [u32; 5] {
    let digit = |by: u32| u32::from(b'0') + ms / by % 10;
    [0x20, digit(1000), digit(100), digit(10), digit(1)]
}

/// What the window got.
#[derive(Default)]
pub struct Typed {
    digits: Option<(u32, u32)>,
    pub delays: Vec<f64>,
    /// Times that did not come whole.
    pub broken: u32,
}

impl Typed {
    /// A key went down at `now`, in milliseconds.
    // Without Windows only the test has a window.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn key(&mut self, key: u32, now: u32) {
        match (key, self.digits) {
            (0x20, before) => {
                self.broken += u32::from(before.is_some());
                self.digits = Some((0, 0));
            }
            (0x30..=0x39, Some((value, n))) => {
                let value = value * 10 + key - 0x30;
                if n < 3 {
                    self.digits = Some((value, n + 1));
                    return;
                }
                self.digits = None;
                // The clocks may differ by a little the other way.
                let late = (now % 10_000 + 10_000 - value) % 10_000;
                let late = f64::from(late);
                let late = if late > 9_000.0 {
                    late - 10_000.0
                } else {
                    late
                };
                self.delays.push(late);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_reads_the_time() {
        let mut typed = Typed::default();
        let mut send = |ms: u32, late: i32, n: usize| {
            for k in &keys(ms)[..n] {
                typed.key(*k, ms.wrapping_add_signed(late));
            }
        };
        send(123_456, 7, 5);
        // Over the end of the four digits, and a clock that is behind.
        send(9_998, 5, 5);
        send(50_001, -3, 5);
        // One that is cut off, and the next one.
        send(1, 1, 3);
        send(2_000, 2_500, 5);
        assert_eq!(typed.delays, [7.0, 5.0, -3.0, 2_500.0]);
        assert_eq!(typed.broken, 1);
    }
}
