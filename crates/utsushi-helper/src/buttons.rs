//! The mouse buttons of one connection, as RFB button masks: which to press
//! and release for a pointer event. Platform-independent, so that its tests
//! run on Linux.
//!
//! Like [`crate::keyboard`] it records what the system took: a button whose
//! press was refused is not released (P2 stage 5, finding F12). The release
//! of the right button, for one, opens a context menu even if the button was
//! not down.

use utsushi::helper::HELD_BUTTONS as HELD;

/// Bit `n` of a mask is button `n + 1`.
pub const LEFT: u8 = 1 << 0;
pub const MIDDLE: u8 = 1 << 1;
pub const RIGHT: u8 = 1 << 2;
pub const WHEEL_UP: u8 = 1 << 3;
pub const WHEEL_DOWN: u8 = 1 << 4;
pub const WHEEL_LEFT: u8 = 1 << 5;
pub const WHEEL_RIGHT: u8 = 1 << 6;

/// One button to press or release. A wheel button is only pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Button {
    /// One bit of a mask.
    pub bit: u8,
    pub down: bool,
}

/// The buttons of one connection.
#[derive(Clone, Copy, Debug, Default)]
pub struct ConnectionButtons {
    /// The mask the client last sent.
    mask: u8,
    /// The buttons pressed and not yet released.
    down: u8,
}

fn bits(mask: u8, down: bool) -> impl Iterator<Item = Button> {
    (0..7)
        .map(|n| 1 << n)
        .filter(move |bit| mask & bit != 0)
        .map(move |bit| Button { bit, down })
}

impl ConnectionButtons {
    /// What a pointer event with this mask changes: presses, then releases.
    /// A refused press is not tried again while the client holds the button,
    /// since by then the pointer is elsewhere; a refused release is.
    pub fn event(&mut self, mask: u8) -> Vec<Button> {
        let pressed = mask & !self.mask;
        let released = self.down & !mask;
        self.mask = mask;
        bits(pressed, true).chain(bits(released, false)).collect()
    }

    /// Takes over buttons that the last helper left down.
    pub fn adopt(&mut self, buttons: u8) {
        self.down |= buttons & HELD;
    }

    /// Everything still held, released.
    pub fn release_all(&self) -> Vec<Button> {
        bits(self.down, false).collect()
    }

    /// Records the presses and releases the system took.
    pub fn injected(&mut self, buttons: &[Button]) {
        for b in buttons {
            if b.down {
                self.down |= b.bit & HELD;
            } else {
                self.down &= !b.bit;
            }
        }
    }

    /// No button is held.
    pub fn is_empty(&self) -> bool {
        self.down == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(bit: u8) -> Button {
        Button { bit, down: true }
    }

    fn release(bit: u8) -> Button {
        Button { bit, down: false }
    }

    #[test]
    fn a_mask_change_presses_and_releases() {
        let mut b = ConnectionButtons::default();
        let step = b.event(LEFT | WHEEL_UP);
        assert_eq!(step, [press(LEFT), press(WHEEL_UP)]);
        b.injected(&step);
        // The wheel is not released.
        let step = b.event(RIGHT);
        assert_eq!(step, [press(RIGHT), release(LEFT)]);
        b.injected(&step);
        assert_eq!(b.release_all(), [release(RIGHT)]);
        b.injected(&b.release_all());
        assert!(b.is_empty());
    }

    #[test]
    fn adopted_buttons_are_released_and_wheels_are_not() {
        let mut b = ConnectionButtons::default();
        b.adopt(LEFT | WHEEL_UP | 0x80);
        assert_eq!(b.release_all(), [release(LEFT)]);
        assert_eq!(HELD, LEFT | MIDDLE | RIGHT);
    }

    #[test]
    fn a_refused_press_is_neither_released_nor_repeated() {
        let mut b = ConnectionButtons::default();
        assert_eq!(b.event(RIGHT), [press(RIGHT)]);
        b.injected(&[]);
        assert_eq!(b.event(RIGHT), []);
        assert_eq!(b.release_all(), []);
        assert_eq!(b.event(0), []);
        assert_eq!(b.event(RIGHT), [press(RIGHT)]);
    }

    #[test]
    fn a_refused_release_is_tried_again() {
        let mut b = ConnectionButtons::default();
        let step = b.event(LEFT);
        b.injected(&step);
        assert_eq!(b.event(0), [release(LEFT)]);
        b.injected(&[]);
        let step = b.event(0);
        assert_eq!(step, [release(LEFT)]);
        b.injected(&step);
        assert_eq!(b.event(0), []);
    }
}
