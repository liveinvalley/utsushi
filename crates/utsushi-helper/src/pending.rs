//! The captured picture, and what of it the service has not been given yet
//! (P3 instruction §3.6). No Windows code, so that it is tested on Linux.
//!
//! Everything the helper publishes comes from [`Pending::take`]. So a black
//! first picture that is held back cannot get out another way: not by a new
//! section, not by a request for everything, and not by a tick.

use std::time::{Duration, Instant};

use tracing::{info, warn};
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};

/// The longest a black first picture is held back (design §7.1).
pub const HOLD: Duration = Duration::from_secs(1);

/// Every pixel has zero blue, green and red.
pub fn all_black(pixels: &[u8]) -> bool {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[..3] == [0, 0, 0])
}

/// What is to be published.
pub struct Publish<'a> {
    pub frame: FrameRef<'a>,
    pub dirty: Vec<Rect>,
}

pub struct Pending {
    /// The captured picture, rows packed.
    frame: Option<(FrameSize, Vec<u8>)>,
    /// What changed since the last publish, if not `full`.
    dirty: Vec<Rect>,
    full: bool,
    /// Since when a black first picture is held back. `full` is set as long.
    held: Option<Instant>,
}

impl Default for Pending {
    fn default() -> Self {
        Self {
            frame: None,
            dirty: Vec::new(),
            full: true,
            held: None,
        }
    }
}

impl Pending {
    /// A whole picture arrived. `black_first`: it is the first one of a new
    /// duplication, and black in every pixel.
    ///
    /// A second such picture, after the duplication was created again, is held
    /// back too, but only until the end of the first one's second: a black
    /// screen is never late by more than that.
    pub fn picture(&mut self, size: FrameSize, pixels: Vec<u8>, black_first: bool, now: Instant) {
        self.frame = Some((size, pixels));
        self.everything();
        if black_first {
            self.held.get_or_insert(now);
        } else {
            self.release(now, "the next picture");
        }
    }

    /// The picture changed: `patches` holds the new pixels of each of `rects`,
    /// rows packed.
    pub fn change(&mut self, rects: Vec<Rect>, patches: &[Vec<u8>], now: Instant) {
        for (rect, patch) in rects.iter().zip(patches) {
            if !self.write(*rect, patch) {
                // The capture thread never sends this; if it did, the whole
                // picture keeps the service right.
                warn!(?rect, "patch outside the picture; publishing everything");
                self.full = true;
            }
        }
        self.dirty.extend(rects);
        self.release(now, "the next picture");
    }

    /// The next publish has the whole picture.
    pub fn everything(&mut self) {
        self.full = true;
        self.dirty.clear();
    }

    /// What to publish now into a section of size `section`, if there is one.
    /// It stays pending until [`Self::published`].
    pub fn take(&mut self, section: Option<FrameSize>, now: Instant) -> Option<Publish<'_>> {
        if let Some(since) = self.held {
            if now.saturating_duration_since(since) < HOLD {
                return None;
            }
            self.release(now, "the time limit");
        }
        if self.frame.as_ref().map(|(size, _)| *size) != section || section.is_none() {
            // Everything, once there is a section of the picture's size.
            self.everything();
            return None;
        }
        if !self.full && self.dirty.is_empty() {
            return None;
        }
        let (size, pixels) = self.frame.as_ref()?;
        let dirty = if self.full {
            vec![size.full()]
        } else {
            self.dirty.clone()
        };
        let frame = FrameRef::new(pixels, *size, size.width as usize * 4)
            .expect("the picture holds width * height pixels");
        Some(Publish { frame, dirty })
    }

    /// What [`Self::take`] gave was published.
    pub fn published(&mut self) {
        self.full = false;
        self.dirty.clear();
    }

    /// Ends the hold, if there is one.
    fn release(&mut self, now: Instant, by: &str) {
        if let Some(since) = self.held.take() {
            let held_ms = now.saturating_duration_since(since).as_millis();
            info!(held_ms, ended_by = by, "black first picture was held back");
        }
    }

    /// Copies a packed patch into `rect` of the picture. `false` if it does
    /// not fit, and then nothing is written.
    fn write(&mut self, rect: Rect, patch: &[u8]) -> bool {
        let Some((size, pixels)) = &mut self.frame else {
            return false;
        };
        let row = rect.w as usize * 4;
        if !rect.is_inside(*size) || patch.len() != row * rect.h as usize {
            return false;
        }
        let stride = size.width as usize * 4;
        for (y, line) in patch.chunks_exact(row.max(1)).enumerate() {
            let start = (rect.y as usize + y) * stride + rect.x as usize * 4;
            pixels[start..start + row].copy_from_slice(line);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: FrameSize = FrameSize::new(4, 2);
    const OTHER: FrameSize = FrameSize::new(2, 2);

    fn filled(size: FrameSize, value: u8) -> Vec<u8> {
        vec![value; (size.width * size.height * 4) as usize]
    }

    /// A publisher with a section, and a clock.
    struct Rig {
        pending: Pending,
        section: Option<FrameSize>,
        start: Instant,
        now: Instant,
    }

    impl Rig {
        fn new() -> Self {
            let now = Instant::now();
            Self {
                pending: Pending::default(),
                section: Some(SIZE),
                start: now,
                now,
            }
        }

        /// It is `ms` after the start.
        fn at(&mut self, ms: u64) -> &mut Self {
            self.now = self.start + Duration::from_millis(ms);
            self
        }

        /// The first picture of a new duplication.
        fn first(&mut self, size: FrameSize, value: u8) {
            let pixels = filled(size, value);
            let black = all_black(&pixels);
            self.pending.picture(size, pixels, black, self.now);
        }

        /// Any other whole picture: GDI's, or one after a change of size.
        fn whole(&mut self, value: u8) {
            let pixels = filled(SIZE, value);
            self.pending.picture(SIZE, pixels, false, self.now);
        }

        /// One pixel changes.
        fn change(&mut self, x: u32, value: u8) -> Rect {
            let rect = Rect {
                x,
                y: 1,
                w: 1,
                h: 1,
            };
            self.pending.change(vec![rect], &[vec![value; 4]], self.now);
            rect
        }

        /// What is published now: the pixels and the damage.
        fn publish(&mut self) -> Option<(Vec<u8>, Vec<Rect>)> {
            let p = self.pending.take(self.section, self.now)?;
            let published = (p.frame.pixels().to_vec(), p.dirty);
            self.pending.published();
            Some(published)
        }
    }

    /// The pixels of a picture of one value, with one pixel changed.
    fn with_pixel(value: u8, x: usize, pixel: u8) -> Vec<u8> {
        let mut pixels = filled(SIZE, value);
        let at = (SIZE.width as usize + x) * 4;
        pixels[at..at + 4].fill(pixel);
        pixels
    }

    #[test]
    fn a_black_first_picture_waits_for_the_next_one() {
        let mut r = Rig::new();
        r.first(SIZE, 0);
        assert_eq!(r.publish(), None);
        assert_eq!(r.at(999).publish(), None);
        // The change comes together with the picture that was held.
        r.change(2, 7);
        assert_eq!(r.publish(), Some((with_pixel(0, 2, 7), vec![SIZE.full()])));
        // From then on, changes only.
        let rect = r.at(1100).change(0, 0);
        assert_eq!(r.publish().unwrap().1, [rect]);
        assert_eq!(r.publish(), None);
    }

    #[test]
    fn a_black_first_picture_is_published_after_a_second() {
        let mut r = Rig::new();
        r.at(50).first(SIZE, 0);
        assert_eq!(r.at(1049).publish(), None);
        assert_eq!(
            r.at(1050).publish(),
            Some((filled(SIZE, 0), vec![SIZE.full()]))
        );
        assert_eq!(r.publish(), None);
    }

    #[test]
    fn another_first_picture_is_not_held() {
        let mut r = Rig::new();
        r.first(SIZE, 9);
        assert_eq!(r.publish().unwrap().0, filled(SIZE, 9));
        // One pixel is enough. Alpha does not count: Windows leaves it open.
        assert!(!all_black(&with_pixel(0, 1, 1)));
        assert!(all_black(&[0, 0, 0, 255, 0, 0, 0, 0]));
        assert!(!all_black(&[0, 0, 0, 0, 0, 0, 1, 0]));
    }

    /// Black by GDI, or by a change in the same duplication, is what the
    /// screen shows.
    #[test]
    fn a_black_picture_that_is_not_the_first_is_not_held() {
        let mut r = Rig::new();
        r.whole(0);
        assert_eq!(r.publish().unwrap().0, filled(SIZE, 0));
    }

    /// The ways that asked for a publish before the hold was there.
    #[test]
    fn nothing_lets_the_held_picture_out() {
        let mut r = Rig::new();
        r.first(SIZE, 9);
        r.publish().unwrap();
        r.at(100).first(SIZE, 0);
        // RequestFull, or a tick while everything is pending.
        r.pending.everything();
        assert_eq!(r.publish(), None);
        // No section, then a new one.
        r.section = None;
        assert_eq!(r.publish(), None);
        r.section = Some(SIZE);
        assert_eq!(r.at(500).publish(), None);
        // The next whole picture lets out itself.
        r.whole(5);
        assert_eq!(r.publish(), Some((filled(SIZE, 5), vec![SIZE.full()])));
    }

    /// The hold does not start again with each duplication, or a black screen
    /// whose duplication is lost again and again would never be shown.
    #[test]
    fn a_new_duplication_does_not_prolong_the_hold() {
        let mut r = Rig::new();
        r.first(SIZE, 0);
        r.section = Some(OTHER);
        r.at(900).first(OTHER, 0);
        assert_eq!(r.publish(), None);
        assert_eq!(r.at(1000).publish().unwrap().0, filled(OTHER, 0));
        // A later one is held for its own second.
        r.at(5000).first(OTHER, 0);
        assert_eq!(r.at(5999).publish(), None);
        assert!(r.at(6000).publish().is_some());
        // And one that is not black ends it.
        r.at(7000).first(OTHER, 0);
        assert_eq!(r.publish(), None);
        r.first(OTHER, 3);
        assert_eq!(r.publish().unwrap().0, filled(OTHER, 3));
    }

    /// The time runs out while there is no section of the picture's size: the
    /// picture is published once there is.
    #[test]
    fn the_hold_ends_without_a_section() {
        let mut r = Rig::new();
        r.section = Some(OTHER);
        r.first(SIZE, 0);
        assert_eq!(r.at(1000).publish(), None);
        r.section = Some(SIZE);
        assert_eq!(r.publish(), Some((filled(SIZE, 0), vec![SIZE.full()])));
    }

    /// If the section's mutex could not be had, nothing is lost.
    #[test]
    fn what_was_not_published_stays_pending() {
        let mut r = Rig::new();
        r.first(SIZE, 9);
        r.publish().unwrap();
        let a = r.change(0, 1);
        assert_eq!(r.pending.take(r.section, r.now).unwrap().dirty, [a]);
        let b = r.change(3, 2);
        assert_eq!(r.publish().unwrap().1, [a, b]);
    }

    #[test]
    fn a_patch_that_does_not_fit_makes_everything_pending() {
        let mut r = Rig::new();
        r.first(SIZE, 9);
        r.publish().unwrap();
        r.change(SIZE.width, 1);
        assert_eq!(r.publish(), Some((filled(SIZE, 9), vec![SIZE.full()])));
    }
}
