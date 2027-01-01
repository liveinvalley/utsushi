//! A synthetic frame source driven step by step by the test.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use utsushi::net::{CursorShape, FrameSource, SourceEvent};
use utsushi_fb::cursor::{PointerShapeInfo, PointerShapeType};
use utsushi_fb::damage::Move;
use utsushi_fb::frame::FrameRef;
use utsushi_fb::rect::{FrameSize, Rect};

/// A BGRA32 frame, rows `4 * width` bytes apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Model {
    pub fn new(width: u32, height: u32, t: u32) -> Self {
        let mut m = Self {
            width,
            height,
            pixels: vec![0; width as usize * height as usize * 4],
        };
        m.paint(Rect::new(0, 0, width, height), t);
        m
    }

    fn offset(&self, x: u32, y: u32) -> usize {
        (y as usize * self.width as usize + x as usize) * 4
    }

    /// Fills `r` with the pattern of time `t`.
    pub fn paint(&mut self, r: Rect, t: u32) {
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                let o = self.offset(x, y);
                self.pixels[o] = (x.wrapping_mul(7).wrapping_add(t)) as u8;
                self.pixels[o + 1] = (y.wrapping_mul(13).wrapping_add(t.wrapping_mul(3))) as u8;
                self.pixels[o + 2] = ((x ^ y).wrapping_add(t.wrapping_mul(5))) as u8;
                self.pixels[o + 3] = 0xff;
            }
        }
    }

    /// The part of the picture in `r`, by itself.
    pub fn part(&self, r: Rect) -> Self {
        let mut pixels = Vec::new();
        for y in r.y..r.y + r.h {
            pixels.extend(&self.pixels[self.offset(r.x, y)..][..r.w as usize * 4]);
        }
        Self {
            width: r.w,
            height: r.h,
            pixels,
        }
    }

    /// The picture at 1/N, each pixel the rounded mean of those that it stands for.
    pub fn scaled(&self, n: u32) -> Self {
        let (width, height) = (self.width.div_ceil(n), self.height.div_ceil(n));
        let mut pixels = Vec::new();
        for (y, x) in (0..height).flat_map(|y| (0..width).map(move |x| (y, x))) {
            let rows = y * n..((y + 1) * n).min(self.height);
            let (mut sum, mut count) = ([0u32; 4], 0);
            for j in rows {
                for i in x * n..((x + 1) * n).min(self.width) {
                    let at = self.offset(i, j);
                    (0..4).for_each(|c| sum[c] += u32::from(self.pixels[at + c]));
                    count += 1;
                }
            }
            pixels.extend(sum.map(|s| ((2 * s + count) / (2 * count)) as u8));
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    /// The picture with a colour pointer whose upper left corner is at `(px, py)`.
    pub fn with_pointer(&self, shape: &CursorShape, px: i32, py: i32) -> Self {
        assert_eq!(shape.info.shape_type, PointerShapeType::Color);
        let mut with = self.clone();
        for (i, from) in shape.buffer.chunks(4).enumerate() {
            let x = px + (i as u32 % shape.info.width) as i32;
            let y = py + (i as u32 / shape.info.width) as i32;
            if !(0..self.width as i32).contains(&x) || !(0..self.height as i32).contains(&y) {
                continue;
            }
            let at = self.offset(x as u32, y as u32);
            let alpha = f64::from(from[3]) / 255.0;
            for (to, v) in with.pixels[at..at + 3].iter_mut().zip(from) {
                let mixed = f64::from(*v) * alpha + f64::from(*to) * (1.0 - alpha);
                *to = mixed.round() as u8;
            }
        }
        with
    }

    /// Copies `src` to `(dx, dy)` as if through a temporary buffer.
    pub fn copy(&mut self, src: Rect, dx: u32, dy: u32) {
        let old = self.pixels.clone();
        for y in 0..src.h {
            for x in 0..src.w {
                let from = self.offset(src.x + x, src.y + y);
                let to = self.offset(dx + x, dy + y);
                self.pixels[to..to + 4].copy_from_slice(&old[from..from + 4]);
            }
        }
    }
}

struct Message {
    model: Model,
    event: SourceEvent,
}

pub struct SyntheticSource {
    /// The places of the outputs; empty: one, which is the whole frame.
    pub places: Vec<Rect>,
    model: Model,
    events: Receiver<Message>,
    applied: Sender<()>,
    started: bool,
}

impl FrameSource for SyntheticSource {
    fn frame(&self) -> FrameRef<'_> {
        FrameRef::new(
            &self.model.pixels,
            FrameSize::new(self.model.width, self.model.height),
            self.model.width as usize * 4,
        )
        .expect("valid model")
    }

    fn outputs(&self) -> Vec<Rect> {
        if self.places.is_empty() {
            vec![self.size().full()]
        } else {
            self.places.clone()
        }
    }

    fn next_event(&mut self) -> Option<SourceEvent> {
        // The hub calls again only after it has applied the previous event.
        if self.started {
            let _ = self.applied.send(());
        }
        self.started = true;
        let message = self.events.recv().ok()?;
        self.model = message.model;
        Some(message.event)
    }
}

/// Drives a [`SyntheticSource`] and keeps the frame it should show.
pub struct Controller {
    pub model: Model,
    t: u32,
    rng: u64,
    events: Sender<Message>,
    applied: Receiver<()>,
}

impl Controller {
    pub fn new(width: u32, height: u32, seed: u64) -> (Self, SyntheticSource) {
        let (events_tx, events_rx) = channel();
        let (applied_tx, applied_rx) = channel();
        let model = Model::new(width, height, 0);
        let source = SyntheticSource {
            places: Vec::new(),
            model: model.clone(),
            events: events_rx,
            applied: applied_tx,
            started: false,
        };
        let controller = Self {
            model,
            t: 0,
            rng: seed | 1,
            events: events_tx,
            applied: applied_rx,
        };
        (controller, source)
    }

    fn random(&mut self, below: u32) -> u32 {
        // xorshift64
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng % u64::from(below.max(1))) as u32
    }

    fn random_rect(&mut self, min: u32) -> Rect {
        let w = min + self.random(self.model.width - min + 1);
        let h = min + self.random(self.model.height - min + 1);
        let x = self.random(self.model.width - w + 1);
        let y = self.random(self.model.height - h + 1);
        Rect::new(x, y, w, h)
    }

    /// Sends the event with the current model and waits until the hub has
    /// applied it.
    pub fn send(&mut self, event: SourceEvent) {
        self.events
            .send(Message {
                model: self.model.clone(),
                event,
            })
            .expect("source running");
        self.applied
            .recv_timeout(Duration::from_secs(10))
            .expect("hub applied the event");
    }

    /// Repaints one rectangle.
    pub fn paint(&mut self) {
        self.t += 1;
        let r = self.random_rect(1);
        self.model.paint(r, self.t);
        self.send(SourceEvent::Frame {
            moves: Vec::new(),
            dirty: vec![r],
        });
    }

    /// Scrolls a region up and paints the rows it exposes.
    pub fn scroll(&mut self) {
        self.t += 1;
        let region = self.random_rect(2);
        let k = 1 + self.random(region.h - 1);
        let src = Rect::new(region.x, region.y + k, region.w, region.h - k);
        self.model.copy(src, region.x, region.y);
        let exposed = Rect::new(region.x, region.y + region.h - k, region.w, k);
        self.model.paint(exposed, self.t);
        self.send(SourceEvent::Frame {
            moves: vec![Move {
                src,
                dst_x: region.x,
                dst_y: region.y,
            }],
            dirty: vec![exposed],
        });
    }

    /// Drags one or two windows: each is copied to a new place and its old
    /// place repainted.
    pub fn drag(&mut self) {
        self.t += 1;
        let mut moves = Vec::new();
        let mut dirty = Vec::new();
        for _ in 0..1 + self.random(2) {
            let src = self.random_rect(1);
            let dst_x = self.random(self.model.width - src.w + 1);
            let dst_y = self.random(self.model.height - src.h + 1);
            self.model.copy(src, dst_x, dst_y);
            moves.push(Move { src, dst_x, dst_y });
            dirty.push(src);
        }
        // The event says: all moves, then the dirty rectangles.
        for r in &dirty {
            self.model.paint(*r, self.t);
        }
        self.send(SourceEvent::Frame { moves, dirty });
    }

    /// One random frame change.
    pub fn random_step(&mut self) {
        match self.random(3) {
            0 => self.paint(),
            1 => self.scroll(),
            _ => self.drag(),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.t += 1;
        self.model = Model::new(width, height, self.t);
        self.send(SourceEvent::SizeChanged);
    }

    pub fn cursor(&mut self, shape: CursorShape) {
        self.send(SourceEvent::CursorShape(shape));
    }

    pub fn cursor_visible(&mut self, visible: bool) {
        self.pointer_at(1, 1, visible);
    }

    pub fn pointer_at(&mut self, x: i32, y: i32, visible: bool) {
        self.send(SourceEvent::CursorPosition { x, y, visible });
    }
}

/// A colour pointer shape of `w` × `h` pixels.
pub fn color_cursor(w: u32, h: u32) -> CursorShape {
    CursorShape {
        info: PointerShapeInfo {
            shape_type: PointerShapeType::Color,
            width: w,
            height: h,
            pitch: w * 4,
            hot_x: 1,
            hot_y: 2,
        },
        buffer: (0..w * h * 4)
            .map(|i| i as u8 | 0x80)
            .collect::<Vec<u8>>()
            .into(),
    }
}
