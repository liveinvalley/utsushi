//! The distance of a move, proposed from marks in two frames (ADR-030).
//!
//! A mark is a place where four pixels in a row are not of one colour and give
//! a key below a limit: about one place in 64. The marks of the frame before
//! are kept; of the new frame only the rows and columns under the dirty
//! rectangles are read again. A mark of the new frame that is also in the
//! frame before votes for the distance between the two places, and the
//! distance with the most votes goes to [`crate::found::check`].
//!
//! Plain Rust that Verus does not see (`verus-coverage-allowlist.txt`): the
//! keys are loops over `u32`s that the compiler turns into operations on many
//! pixels at once, and the votes are in a hash map. No proof rests on it: a
//! wrong distance is one that `check` refuses or that leaves more damage.

use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};

use crate::found::{CELL_H, CELL_W, Found, check};
use crate::frame::FrameRef;
use crate::rect::Rect;

/// A key below this is a mark: one key in 64.
const LIMIT: u32 = 1 << 26;

/// The places of the table of the marks of the frame before.
const SLOTS: usize = 1 << 17;

/// A move has at least this many cells, and a frame with fewer under its dirty
/// rectangles is not one that a resting finder counts.
const MOVED: usize = 4;

/// After this many frames in which at least half of the cells have changed and
/// nothing has moved, and none with a move between them, the finder rests.
const MISSES: u32 = 3;

/// While it rests, the finder looks at one frame in this many.
const EVERY: u32 = 8;

/// The sides of a frame are below this: a mark holds its place in 16 bits.
const LONGEST: usize = 1 << 16;

/// A mark: its key and its column.
type Mark = (u32, u16);

/// The keys of the places of a row: `keys[x]` is of the pixels `x..x + 4`.
/// `values` is room for one number a pixel.
fn row_keys(row: &[u8], values: &mut [u32], keys: &mut [u32]) {
    let pixels = row.as_chunks::<4>().0;
    for (value, pixel) in values.iter_mut().zip(pixels) {
        *value = (u32::from_le_bytes(*pixel) & 0x00ff_ffff).wrapping_mul(0x9e37_79b1);
    }
    let n = values
        .len()
        .min(pixels.len())
        .saturating_sub(3)
        .min(keys.len());
    let (a, b, c, d) = (
        &values[..n],
        &values[1..n + 1],
        &values[2..n + 2],
        &values[3..n + 3],
    );
    for x in 0..n {
        let sum = a[x]
            .wrapping_add(b[x].wrapping_mul(3))
            .wrapping_add(c[x].wrapping_mul(5))
            .wrapping_add(d[x].wrapping_mul(7));
        keys[x] = sum ^ (sum >> 15);
    }
}

/// Adds the marks of `row`, whose first pixel is in column `base`, to `out`.
fn marks_of(row: &[u8], base: usize, values: &mut [u32], keys: &mut [u32], out: &mut Vec<Mark>) {
    let w = row.len() / 4;
    row_keys(row, &mut values[..w], &mut keys[..w]);
    let n = w.saturating_sub(3);
    for (group, part) in keys[..n].chunks(16).enumerate() {
        // Most groups have no mark: one look at the whole group.
        if part.iter().filter(|key| **key < LIMIT).count() == 0 {
            continue;
        }
        for (i, key) in part.iter().enumerate() {
            let x = group * 16 + i;
            let one_colour = values[x] == values[x + 1]
                && values[x + 1] == values[x + 2]
                && values[x + 2] == values[x + 3];
            if *key < LIMIT && !one_colour {
                out.push((*key, (base + x) as u16));
            }
        }
    }
}

/// The bytes of the first `w` pixels of row `y`.
fn row_of<'a>(frame: &FrameRef<'a>, w: usize, y: usize) -> &'a [u8] {
    let start = y * frame.stride();
    &frame.pixels()[start..start + 4 * w]
}

/// Half of the cells of the frame, rounded down.
fn most_of(frame: &FrameRef<'_>) -> usize {
    let (w, h) = (frame.size().width as usize, frame.size().height as usize);
    w.div_ceil(CELL_W) * h.div_ceil(CELL_H) / 2
}

/// The cells under the dirty rectangles; one under two of them counts twice.
fn cells_under(frame: &FrameRef<'_>, dirty: &[Rect]) -> usize {
    let (w, h) = (frame.size().width as usize, frame.size().height as usize);
    let mut cells = 0usize;
    for rect in dirty {
        let (x0, y0) = ((rect.x as usize).min(w), (rect.y as usize).min(h));
        let x1 = (rect.x as usize).saturating_add(rect.w as usize).min(w);
        let y1 = (rect.y as usize).saturating_add(rect.h as usize).min(h);
        if x0 < x1 && y0 < y1 {
            let across = x1.div_ceil(CELL_W) - x0 / CELL_W;
            cells = cells.saturating_add(across.saturating_mul(y1.div_ceil(CELL_H) - y0 / CELL_H));
        }
    }
    cells
}

/// A cheap hash for distances.
#[derive(Default, Clone, Copy)]
struct Mix(u64);

impl Hasher for Mix {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }
    }

    fn write_i32(&mut self, n: i32) {
        self.0 = (self.0.rotate_left(29) ^ u64::from(n as u32)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

impl BuildHasher for Mix {
    type Hasher = Mix;

    fn build_hasher(&self) -> Mix {
        Mix(0)
    }
}

/// Finds a move between the frame before and the new frame.
pub struct Finder {
    /// The size of the frame that `rows` holds the marks of; `None`: of none.
    size: Option<(usize, usize)>,
    /// The marks of every row.
    rows: Vec<Vec<Mark>>,
    /// The marks of the frame before by key: key, column, row.
    table: Vec<(u32, u16, u16)>,
    /// The columns to read in every row of the new frame.
    spans: Vec<Option<(usize, usize)>>,
    votes: HashMap<(i32, i32), u32, Mix>,
    values: Vec<u32>,
    keys: Vec<u32>,
    /// The frames in a row without a move.
    misses: u32,
    /// The frames since the finder began to rest.
    rested: u32,
}

impl Default for Finder {
    fn default() -> Self {
        Self::new()
    }
}

impl Finder {
    pub fn new() -> Self {
        Finder {
            size: None,
            rows: Vec::new(),
            table: Vec::new(),
            spans: Vec::new(),
            votes: HashMap::with_hasher(Mix(0)),
            values: Vec::new(),
            keys: Vec::new(),
            misses: 0,
            rested: 0,
        }
    }

    /// The marks say nothing of the frame before any more: it has changed
    /// without [`Finder::find`] seeing the change.
    pub fn forget(&mut self) {
        self.size = None;
    }

    /// Reads again the marks of the rows and columns in `spans`.
    fn read(&mut self, frame: &FrameRef<'_>, w: usize) {
        for (y, span) in self.spans.iter().enumerate() {
            let Some((x0, x1)) = *span else { continue };
            // A mark is of 4 pixels: those from 3 columns before belong to it.
            let (from, to) = (x0.saturating_sub(3), (x1 + 3).min(w));
            let marks = &mut self.rows[y];
            if from == 0 && to == w {
                marks.clear();
            } else {
                marks.retain(|mark| usize::from(mark.1) < from || usize::from(mark.1) >= x1);
            }
            marks_of(
                &row_of(frame, w, y)[4 * from..4 * to],
                from,
                &mut self.values,
                &mut self.keys,
                marks,
            );
        }
    }

    /// What `cur`, the new frame, has changed against `prev`, the frame
    /// before, of which it differs only inside `dirty`: one move if there is
    /// one worth it, and the damage after it ([`crate::found::found_ok`]).
    /// A finder that rests gives the changed cells and looks for no move.
    /// `None` if the frames do not fit: then `dirty` stands.
    ///
    /// The frame before must be the new frame of the call before, or
    /// [`Finder::forget`] must have been called.
    pub fn find(
        &mut self,
        prev: &FrameRef<'_>,
        cur: &FrameRef<'_>,
        dirty: &[Rect],
    ) -> Option<Found> {
        if self.misses >= MISSES {
            self.forget();
            // A frame too small for a move is not one that the finder waits for.
            let waits = cells_under(prev, dirty) >= MOVED;
            if waits {
                self.rested += 1;
            }
            if !waits || self.rested < EVERY {
                // Resting: no marks and no move, only what has changed.
                return check(prev, cur, dirty, None);
            }
        }
        self.rested = 0;
        let found = self.look(prev, cur, dirty)?;
        if found.m.is_some() {
            self.misses = 0;
        } else if found.changed >= most_of(prev) {
            // Most of the frame has changed, and nothing of it has moved.
            self.misses = self.misses.saturating_add(1);
        }
        Some(found)
    }

    fn look(&mut self, prev: &FrameRef<'_>, cur: &FrameRef<'_>, dirty: &[Rect]) -> Option<Found> {
        let (w, h) = (prev.size().width as usize, prev.size().height as usize);
        let other = cur.size();
        if w < 8
            || h == 0
            || w >= LONGEST
            || h >= LONGEST
            || (other.width as usize) < w
            || (other.height as usize) < h
        {
            self.forget();
            return None;
        }
        if self.size != Some((w, h)) {
            self.size = Some((w, h));
            self.rows.resize_with(h, Vec::new);
            self.values.resize(w, 0);
            self.keys.resize(w, 0);
            self.spans.clear();
            self.spans.resize(h, Some((0, w)));
            self.read(prev, w);
        }
        // The rows under the dirty rectangles, and in each the columns of the
        // cells under them.
        self.spans.clear();
        self.spans.resize(h, None);
        for rect in dirty {
            let (x0, y0) = ((rect.x as usize).min(w), (rect.y as usize).min(h));
            let (x1, y1) = (
                ((rect.x as usize).saturating_add(rect.w as usize)).min(w),
                ((rect.y as usize).saturating_add(rect.h as usize)).min(h),
            );
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let (x0, x1) = (
                x0 / CELL_W * CELL_W,
                x1.div_ceil(CELL_W).saturating_mul(CELL_W).min(w),
            );
            let (y0, y1) = (
                y0 / CELL_H * CELL_H,
                y1.div_ceil(CELL_H).saturating_mul(CELL_H).min(h),
            );
            for span in &mut self.spans[y0..y1] {
                *span = Some(span.map_or((x0, x1), |(a, b)| (a.min(x0), b.max(x1))));
            }
        }
        // The marks of the frame before, then those of the new frame.
        self.table.clear();
        self.table.resize(SLOTS, (u32::MAX, 0, 0));
        for (y, row) in self.rows.iter().enumerate() {
            for &(key, x) in row {
                self.table[key as usize & (SLOTS - 1)] = (key, x, y as u16);
            }
        }
        self.read(cur, w);
        self.votes.clear();
        for (y, span) in self.spans.iter().enumerate() {
            let Some((x0, x1)) = *span else { continue };
            for &(key, x) in &self.rows[y] {
                if usize::from(x) < x0.saturating_sub(3) || usize::from(x) >= x1 {
                    continue;
                }
                let (before, bx, by) = self.table[key as usize & (SLOTS - 1)];
                if before == key {
                    let distance = (i32::from(bx) - i32::from(x), i32::from(by) - y as i32);
                    if distance != (0, 0) {
                        *self.votes.entry(distance).or_default() += 1;
                    }
                }
            }
        }
        let distance = self
            .votes
            .iter()
            .max_by_key(|(distance, votes)| (**votes, **distance))
            .map(|(distance, _)| *distance);
        check(prev, cur, dirty, distance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::Move;
    use crate::rect::FrameSize;

    const W: usize = 640;
    const H: usize = 320;

    /// A frame of noise in blocks of 8×4 pixels, so that a frame has marks
    /// and a picture that is not one colour.
    fn noise(seed: u32) -> Vec<u8> {
        let mut pixels = vec![0u8; 4 * W * H];
        let mut state = seed;
        for y in 0..H {
            for x in 0..W {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = 4 * (y * W + x);
                pixels[at..at + 3].copy_from_slice(&state.to_le_bytes()[1..4]);
            }
        }
        pixels
    }

    fn frame(pixels: &[u8]) -> FrameRef<'_> {
        FrameRef::new(pixels, FrameSize::new(W as u32, H as u32), 4 * W).expect("a frame")
    }

    /// `pixels` with the rectangle moved, and what is uncovered drawn anew.
    fn scrolled(pixels: &[u8], m: Move, seed: u32) -> Vec<u8> {
        let mut after = pixels.to_vec();
        let fresh = noise(seed);
        let (x, y, w, h) = (
            m.src.x as usize,
            m.src.y as usize,
            m.src.w as usize,
            m.src.h as usize,
        );
        let (to_x, to_y) = (m.dst_x as usize, m.dst_y as usize);
        for row in 0..h {
            let from = 4 * ((y + row) * W + x);
            let to = 4 * ((to_y + row) * W + to_x);
            after[to..to + 4 * w].copy_from_slice(&pixels[from..from + 4 * w]);
        }
        // The rows of the source that the destination does not cover.
        for row in y..y + h {
            if row < to_y || row >= to_y + h {
                let at = 4 * (row * W + x);
                after[at..at + 4 * w].copy_from_slice(&fresh[at..at + 4 * w]);
            }
        }
        after
    }

    /// What a client shows that had `before` and takes the move and the
    /// damage of `found` from `after`.
    fn client(before: &[u8], after: &[u8], found: &Found) -> Vec<u8> {
        let mut shown = before.to_vec();
        if let Some(m) = found.m {
            for row in 0..m.src.h as usize {
                let from = 4 * ((m.src.y as usize + row) * W + m.src.x as usize);
                let to = 4 * ((m.dst_y as usize + row) * W + m.dst_x as usize);
                shown[to..to + 4 * m.src.w as usize]
                    .copy_from_slice(&before[from..from + 4 * m.src.w as usize]);
            }
        }
        for rect in &found.left {
            for row in rect.y as usize..(rect.y + rect.h) as usize {
                let at = 4 * (row * W + rect.x as usize);
                shown[at..at + 4 * rect.w as usize]
                    .copy_from_slice(&after[at..at + 4 * rect.w as usize]);
            }
        }
        shown
    }

    fn area(rects: &[Rect]) -> u64 {
        rects.iter().map(|r| u64::from(r.w) * u64::from(r.h)).sum()
    }

    #[test]
    fn a_scroll_is_found_and_little_is_left() {
        let before = noise(1);
        // A window of 512×256 at (64, 32) scrolls up by 48 rows.
        let m = Move {
            src: Rect::new(64, 80, 512, 208),
            dst_x: 64,
            dst_y: 32,
        };
        let after = scrolled(&before, m, 2);
        let dirty = [Rect::new(64, 32, 512, 256)];
        let mut finder = Finder::new();
        let found = finder
            .find(&frame(&before), &frame(&after), &dirty)
            .expect("looked");
        let by = found.m.expect("a move");
        assert_eq!(
            (
                by.dst_x as i32 - by.src.x as i32,
                by.dst_y as i32 - by.src.y as i32
            ),
            (0, -48)
        );
        assert_eq!(client(&before, &after, &found), after);
        // The 48 uncovered rows, and the cells that the move covers in part.
        assert!(area(&found.left) <= 512 * 80, "left: {:?}", found.left);
    }

    #[test]
    fn a_move_to_the_side_is_found() {
        let before = noise(3);
        let m = Move {
            src: Rect::new(32, 64, 320, 192),
            dst_x: 232,
            dst_y: 64,
        };
        let after = scrolled(&before, m, 4);
        let dirty = [Rect::new(32, 64, 520, 192)];
        let mut finder = Finder::new();
        let found = finder
            .find(&frame(&before), &frame(&after), &dirty)
            .expect("looked");
        let by = found.m.expect("a move");
        assert_eq!(
            (
                by.dst_x as i32 - by.src.x as i32,
                by.dst_y as i32 - by.src.y as i32
            ),
            (200, 0)
        );
        assert_eq!(client(&before, &after, &found), after);
    }

    #[test]
    fn a_new_picture_has_no_move() {
        let (before, after) = (noise(5), noise(6));
        let dirty = [Rect::new(0, 0, W as u32, H as u32)];
        let mut finder = Finder::new();
        let found = finder
            .find(&frame(&before), &frame(&after), &dirty)
            .expect("looked");
        assert_eq!(found.m, None);
        assert_eq!(client(&before, &after, &found), after);
    }

    /// Dirty rectangles say more than has changed: what has not changed is
    /// no damage, with a move and without one.
    #[test]
    fn what_has_not_changed_is_not_damage() {
        let before = noise(9);
        let dirty = [Rect::new(0, 0, W as u32, H as u32)];
        // Nothing has changed.
        let mut finder = Finder::new();
        let found = finder
            .find(&frame(&before), &frame(&before), &dirty)
            .expect("looked");
        assert_eq!((found.m, found.left.len(), found.changed), (None, 0, 0));
        // A column in the middle scrolls, and the columns at its sides stay.
        let m = Move {
            src: Rect::new(192, 48, 256, 272),
            dst_x: 192,
            dst_y: 0,
        };
        let after = scrolled(&before, m, 10);
        let found = finder
            .find(&frame(&before), &frame(&after), &dirty)
            .expect("looked");
        assert!(found.m.is_some());
        assert_eq!(client(&before, &after, &found), after);
        assert!(
            found.left.iter().all(|r| r.x >= 192 && r.x + r.w <= 448),
            "left: {:?}",
            found.left
        );
        assert!(area(&found.left) <= 256 * 48, "left: {:?}", found.left);
        // One cell painted anew: it is the damage, and no move.
        let mut painted = after.clone();
        painted[4 * (100 * W + 300)] ^= 1;
        let found = finder
            .find(&frame(&after), &frame(&painted), &dirty)
            .expect("looked");
        assert_eq!((found.m, found.changed), (None, 1));
        assert_eq!(found.left, vec![Rect::new(256, 96, 64, 16)]);
    }

    #[test]
    fn the_marks_follow_the_frames() {
        // Ten scrolls in a row, each found from the marks kept of the one before.
        let mut finder = Finder::new();
        let mut before = noise(7);
        for step in 0..10u32 {
            let m = Move {
                src: Rect::new(0, 32, W as u32, H as u32 - 32),
                dst_x: 0,
                dst_y: 0,
            };
            let after = scrolled(&before, m, 100 + step);
            let dirty = [Rect::new(0, 0, W as u32, H as u32)];
            let found = finder
                .find(&frame(&before), &frame(&after), &dirty)
                .expect("looked");
            assert!(found.m.is_some(), "step {step}");
            assert_eq!(client(&before, &after, &found), after, "step {step}");
            before = after;
        }
    }

    fn tiny_at(x: u32, y: u32) -> [Rect; 1] {
        [Rect::new(x, y, 1, 1)]
    }

    #[test]
    fn the_finder_rests_and_looks_again() {
        let mut finder = Finder::new();
        let dirty = [Rect::new(0, 0, W as u32, H as u32)];
        let tiny = [Rect::new(0, 0, 8, 8)];
        let less = [Rect::new(0, 0, W as u32, H as u32 / 4)];
        let mut before = noise(8);
        // Frames in which less than half has changed do not make it rest,
        // however many there are.
        for step in 0..4 * MISSES {
            let mut after = before.clone();
            let other = noise(150 + step);
            after[..4 * W * (H / 4)].copy_from_slice(&other[..4 * W * (H / 4)]);
            let found = finder
                .find(&frame(&before), &frame(&after), &less)
                .expect("looked");
            assert_eq!(found.m, None);
            before = after;
        }
        let m = Move {
            src: Rect::new(0, 32, W as u32, H as u32 - 32),
            dst_x: 0,
            dst_y: 0,
        };
        let after = scrolled(&before, m, 190);
        let found = finder.find(&frame(&before), &frame(&after), &dirty);
        assert!(found.is_some_and(|found| found.m.is_some()));
        before = after;
        for step in 0..MISSES {
            // A frame with a small change between them does not count, and
            // neither does it make the finder start anew.
            let mut small = before.clone();
            small[0] ^= 1;
            let found = finder
                .find(&frame(&before), &frame(&small), &tiny)
                .expect("looked");
            assert_eq!((found.m, found.changed), (None, 1));
            let after = noise(200 + step);
            let found = finder
                .find(&frame(&small), &frame(&after), &dirty)
                .expect("looked");
            assert_eq!(found.m, None);
            before = after;
        }
        // While it rests, a small frame is not one of the frames it counts,
        // and the damage is still only what has changed.
        let mut small = before.clone();
        small[4 * (100 * W + 300)] ^= 1;
        let found = finder
            .find(&frame(&before), &frame(&small), &tiny_at(300, 100))
            .expect("the changed cells");
        assert_eq!((found.m, found.changed), (None, 1));
        assert_eq!(found.left, vec![Rect::new(300, 100, 1, 1)]);
        before = small;
        // It rests: a scroll is not found before the frame it looks at again.
        let m = Move {
            src: Rect::new(0, 32, W as u32, H as u32 - 32),
            dst_x: 0,
            dst_y: 0,
        };
        let mut found_at = None;
        for step in 1..=2 * EVERY {
            let after = scrolled(&before, m, 300 + step);
            let found = finder
                .find(&frame(&before), &frame(&after), &dirty)
                .expect("a move or the changed cells");
            assert_eq!(client(&before, &after, &found), after);
            before = after;
            if found.m.is_some() {
                found_at = Some(step);
                break;
            }
        }
        assert_eq!(found_at, Some(EVERY));
        // And it does not rest any more.
        let after = scrolled(&before, m, 400);
        let found = finder.find(&frame(&before), &frame(&after), &dirty);
        assert!(found.is_some_and(|found| found.m.is_some()));
    }
}
