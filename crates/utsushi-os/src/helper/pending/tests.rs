use super::*;

const SIZE: FrameSize = FrameSize::new(4, 2);
const OTHER: FrameSize = FrameSize::new(2, 2);

fn filled(size: FrameSize, value: u8) -> Vec<u8> {
    vec![value; (size.width * size.height * 4) as usize]
}

fn place(left: i32, top: i32, size: FrameSize) -> Place {
    Place {
        left,
        top,
        width: size.width,
        height: size.height,
    }
}

/// A publisher with a section, and a clock.
struct Rig {
    pending: Pending,
    /// The arrangement of the section.
    section: Option<u32>,
    /// What the section holds: the writer writes the damage only.
    has: Vec<u8>,
    id: u32,
    now: Millis,
}

impl Rig {
    /// With one output of size [`SIZE`].
    fn new() -> Self {
        Self::with(&[place(0, 0, SIZE)])
    }

    fn with(places: &[Place]) -> Self {
        let mut rig = Self {
            pending: Pending::new(),
            section: None,
            has: Vec::new(),
            id: 0,
            now: 0,
        };
        rig.arrange(places);
        rig.section = Some(1);
        rig
    }

    /// It is `ms` after the start.
    fn at(&mut self, ms: Millis) -> &mut Self {
        self.now = ms;
        self
    }

    fn arrange(&mut self, places: &[Place]) {
        self.id = self.pending.arrange(&places.to_vec(), self.now).unwrap();
        self.has.clear();
    }

    /// The place of an output in the frame.
    fn place(&self, output: usize) -> Rect {
        self.pending.frame().unwrap().arrangement().at()[output]
    }

    fn draw(&mut self, output: usize, picture: Picture, first: bool) -> Result<bool, Refused> {
        let at = self.place(output);
        let surface = match &picture {
            Picture::Full { size, .. } => *size,
            Picture::Partial { .. } => FrameSize::new(at.w, at.h),
        };
        let shot = Shot {
            surface,
            rotation: Rotation::None,
            picture,
        };
        self.pending.draw(output, &shot, first, self.now)
    }

    /// The first picture of a new duplication of output `output`.
    fn first_of(&mut self, output: usize, value: u8) {
        let at = self.place(output);
        let size = FrameSize::new(at.w, at.h);
        let pixels = filled(size, value);
        self.draw(output, Picture::Full { size, pixels }, true)
            .unwrap();
    }

    fn first(&mut self, value: u8) {
        self.first_of(0, value);
    }

    /// Any other whole picture: GDI's, or one after a change of size.
    fn whole(&mut self, value: u8) {
        let pixels = filled(SIZE, value);
        self.draw(0, Picture::Full { size: SIZE, pixels }, false)
            .unwrap();
    }

    /// One pixel of output `output` changes.
    fn change_of(&mut self, output: usize, x: u32, value: u8) -> Result<bool, Refused> {
        let change = Picture::Partial {
            moves: Vec::new(),
            damage: vec![Rect::new(x, 1, 1, 1)],
            patches: vec![vec![value; 4]],
        };
        self.draw(output, change, false)
    }

    /// One pixel changes. Returns its place in the frame.
    fn change(&mut self, x: u32, value: u8) -> Rect {
        self.change_of(0, x, value).unwrap();
        Rect::new(x, 1, 1, 1)
    }

    /// What is published now: the pixels and the damage.
    fn publish(&mut self) -> Option<(Vec<u8>, Vec<Rect>)> {
        let dirty = self.pending.take(self.section, self.now)?;
        let frame = self.pending.frame().unwrap();
        let (width, pixels) = (frame.arrangement().size().width, frame.pixels());
        // A new section holds zeros.
        self.has.resize(pixels.len(), 0);
        for r in &dirty {
            for y in r.y..r.y + r.h {
                let at = |x: u32| ((y * width + x) * 4) as usize;
                let row = at(r.x)..at(r.x + r.w);
                self.has[row.clone()].copy_from_slice(&pixels[row]);
            }
        }
        self.pending.published().unwrap();
        Some((self.has.clone(), dirty))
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
    r.first(0);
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
    r.at(50).first(0);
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
    r.first(9);
    assert_eq!(r.publish().unwrap().0, filled(SIZE, 9));
    // One pixel is enough. Alpha does not count: Windows leaves it open.
    let black = |pixels| {
        is_black(&Picture::Full {
            size: FrameSize::new(2, 1),
            pixels,
        })
    };
    assert!(black(vec![0, 0, 0, 255, 0, 0, 0, 0]));
    assert!(!black(vec![0, 0, 0, 0, 0, 0, 1, 0]));
    // Nor is a change black, whatever it holds.
    assert_eq!(r.change_of(0, 0, 0), Ok(false));
}

/// Black by GDI, or by a change in the same duplication, is what the
/// screen shows.
#[test]
fn a_black_picture_that_is_not_the_first_is_not_held() {
    let mut r = Rig::new();
    r.whole(0);
    assert_eq!(r.publish().unwrap().0, filled(SIZE, 0));
}

/// The ways that ask for a publish. The section keeps the picture before.
#[test]
fn nothing_lets_the_held_picture_out() {
    let mut r = Rig::new();
    r.first(9);
    r.publish().unwrap();
    r.at(100).first(0);
    assert_eq!(r.publish(), None);
    // RequestFull.
    r.pending.everything();
    assert_eq!(r.publish(), None);
    r.section = None;
    assert_eq!(r.at(500).publish(), None);
    // The next whole picture lets out itself.
    r.section = Some(1);
    r.whole(5);
    assert_eq!(r.publish().unwrap().0, filled(SIZE, 5));
}

/// The hold does not start again with each duplication, or a black screen
/// whose duplication is lost again and again would never be shown.
#[test]
fn a_new_duplication_does_not_prolong_the_hold() {
    let mut r = Rig::new();
    r.first(0);
    r.at(500).first(0);
    r.at(900).arrange(&[place(0, 0, OTHER)]);
    r.section = Some(2);
    r.first(0);
    assert_eq!(r.at(999).publish(), None);
    assert_eq!(r.at(1000).publish().unwrap().0, filled(OTHER, 0));
    // A later one is held for its own second.
    r.at(5000).first(0);
    assert_eq!(r.at(5999).publish(), None);
    assert!(r.at(6000).publish().is_some());
    // And one that is not black ends it.
    r.at(7000).first(0);
    assert_eq!(r.publish(), None);
    r.first(3);
    assert_eq!(r.publish().unwrap().0, filled(OTHER, 3));
}

/// The time runs out while there is no section for the arrangement: the
/// picture is published once there is.
#[test]
fn the_hold_ends_without_a_section() {
    let mut r = Rig::new();
    r.section = Some(7);
    r.first(0);
    assert_eq!(r.at(1000).publish(), None);
    r.section = Some(1);
    assert_eq!(r.publish(), Some((filled(SIZE, 0), vec![SIZE.full()])));
}

/// If the section's mutex could not be had, nothing is lost.
#[test]
fn what_was_not_published_stays_pending() {
    let mut r = Rig::new();
    r.first(9);
    r.publish().unwrap();
    let a = r.change(0, 1);
    assert_eq!(r.pending.take(r.section, r.now).unwrap(), [a]);
    let b = r.change(3, 2);
    assert_eq!(r.publish().unwrap().1, [a, b]);
    // What comes between is not taken for published.
    let a = r.change(0, 3);
    assert_eq!(r.pending.take(r.section, r.now).unwrap(), [a]);
    let b = r.change(3, 4);
    r.pending.published().unwrap();
    assert_eq!(r.pending.published(), None);
    assert_eq!(r.publish().unwrap().1, [b]);
}

#[test]
fn a_picture_that_does_not_fit_is_refused() {
    let mut r = Rig::new();
    // A change of nothing.
    assert_eq!(r.change_of(0, 0, 1), Err(Refused));
    r.first(9);
    r.publish().unwrap();
    assert_eq!(r.change_of(0, SIZE.width, 1), Err(Refused));
    let whole = |size, len| Picture::Full {
        size,
        pixels: vec![1; len],
    };
    assert_eq!(r.draw(0, whole(OTHER, 16), false), Err(Refused));
    assert_eq!(r.draw(0, whole(SIZE, 31), false), Err(Refused));
    let turned = Shot {
        surface: SIZE,
        rotation: Rotation::Rotate90,
        picture: whole(SIZE, 32),
    };
    assert_eq!(r.pending.draw(0, &turned, false, r.now), Err(Refused));
    assert_eq!(r.publish(), None);
    // What was refused is lost: a change alone would not show it.
    assert_eq!(r.change_of(0, 0, 1), Err(Refused));
    r.whole(4);
    assert_eq!(r.change_of(0, 0, 1), Ok(false));
    assert_eq!(r.publish().unwrap().0, with_pixel(4, 0, 1));
}

/// Two outputs of one size, side by side: the value of each.
fn halves(r: &mut Rig) -> Option<(u8, u8)> {
    let (pixels, _) = r.publish()?;
    let row = 2 * SIZE.width as usize * 4;
    for line in pixels.chunks_exact(row) {
        let (a, b) = line.split_at(row / 2);
        assert!(a.iter().all(|v| *v == a[0]) && b.iter().all(|v| *v == b[0]));
    }
    Some((pixels[0], pixels[row / 2]))
}

fn two() -> Rig {
    Rig::with(&[place(0, 0, SIZE), place(4, 0, SIZE)])
}

/// Or each change of the outputs would show a frame with holes.
#[test]
fn a_new_arrangement_waits_for_every_output() {
    let mut r = two();
    r.first_of(1, 7);
    assert_eq!(r.at(999).publish(), None);
    r.first_of(0, 5);
    assert_eq!(halves(&mut r), Some((5, 7)));
}

#[test]
fn a_new_arrangement_waits_for_a_second_at_most() {
    let mut r = two();
    assert_eq!(r.at(2000).publish(), None, "there is nothing to show");
    let mut r = two();
    r.at(300).first_of(1, 7);
    assert_eq!(r.at(999).publish(), None);
    assert_eq!(halves(r.at(1000)), Some((0, 7)));
    // The other one comes as damage of its place.
    r.first_of(0, 5);
    assert_eq!(r.publish().unwrap().1, [Rect::new(0, 0, 4, 2)]);
}

/// Or outputs that change more than once in a second would show nothing at all
/// while one of them has no picture.
#[test]
fn the_second_does_not_start_again_with_each_arrangement() {
    let mut r = two();
    for (ms, gap) in [(0, 5), (600, 6), (1200, 7)] {
        r.at(ms).arrange(&[place(0, 0, SIZE), place(gap, 0, SIZE)]);
        r.section = Some(r.id);
        r.first_of(0, 5);
        assert_eq!(r.publish().is_some(), ms >= 1000, "{ms}");
    }
    // After a publish it does.
    r.at(1300).arrange(&[place(0, 0, SIZE), place(5, 0, SIZE)]);
    r.section = Some(r.id);
    r.first_of(0, 5);
    assert_eq!(r.at(2299).publish(), None);
    assert!(r.at(2300).publish().is_some());
}

/// M-1.
#[test]
fn only_the_section_of_the_last_arrangement_is_published_into() {
    let mut r = Rig::new();
    r.first(5);
    r.publish().unwrap();
    r.arrange(&[place(0, 0, SIZE)]);
    r.first(6);
    for section in [None, Some(0), Some(1), Some(3)] {
        r.section = section;
        assert_eq!(r.publish(), None);
    }
    r.section = Some(2);
    assert_eq!(r.publish(), Some((filled(SIZE, 6), vec![SIZE.full()])));
}

#[test]
fn a_number_does_not_come_again() {
    let mut r = Rig::new();
    r.pending.sent = u32::MAX - 1;
    let places = vec![place(0, 0, SIZE)];
    assert_eq!(r.pending.arrange(&places, 0), Ok(u32::MAX));
    let end = Err(NoArrangement::NumbersUsedUp);
    assert_eq!(r.pending.arrange(&places, 0), end);
    let none = Err(NoArrangement::NoFrame);
    assert_eq!(r.pending.arrange(&vec![], 0), none);
}

/// While nothing can be published, the list of damage stays short.
#[test]
fn much_damage_becomes_the_place_of_the_output() {
    let mut r = Rig::new();
    r.first(9);
    r.publish().unwrap();
    for _ in 0..3 * MAX_DAMAGE {
        r.change(1, 1);
        assert!(r.pending.slots[0].damage.len() <= MAX_DAMAGE);
    }
    assert!(r.publish().unwrap().1.contains(&SIZE.full()));
}

/// One output's black first picture holds back that output only, and its
/// last picture stays.
#[test]
fn the_other_outputs_go_on_during_a_hold() {
    let mut r = two();
    r.first_of(0, 5);
    r.first_of(1, 7);
    assert_eq!(halves(&mut r), Some((5, 7)));
    r.at(100).first_of(1, 0);
    assert_eq!(r.publish(), None);
    r.at(200).first_of(0, 6);
    assert_eq!(halves(&mut r), Some((6, 7)));
    r.pending.everything();
    assert_eq!(r.publish().unwrap().1, [Rect::new(0, 0, 4, 2)]);
    assert_eq!(r.at(1099).publish(), None);
    // Its damage is still there.
    assert_eq!(r.at(1100).publish().unwrap().1, [Rect::new(4, 0, 4, 2)]);
    r.pending.everything();
    assert_eq!(halves(&mut r), Some((6, 0)));
}

/// The outputs in one frame, each with a picture that is different in every
/// pixel, as the user would see it. The gap between them stays black.
#[test]
fn outputs_are_upright_at_their_places() {
    let upright = FrameSize::new(3, 2);
    let pixel = |output: u8, x: u32, y: u32| [output, x as u8 + 1, y as u8 + 1, 255];
    let places = [
        [place(0, 0, upright), place(3, 0, upright)],
        // One above the other, with a gap of two rows, and shifted.
        [place(0, 0, upright), place(-2, 4, upright)],
    ];
    for places in places {
        for rotation in [
            Rotation::None,
            Rotation::Rotate90,
            Rotation::Rotate180,
            Rotation::Rotate270,
        ] {
            let mut r = Rig::with(&places);
            for output in 0..2 {
                // The second one is rotated.
                let rotation = if output == 1 {
                    rotation
                } else {
                    Rotation::None
                };
                // Where the pixel of the surface is seen, by hand.
                type Seen = fn(u32, u32) -> (u32, u32);
                let (surface, seen): (_, Seen) = match rotation {
                    Rotation::None => ((3, 2), |x, y| (x, y)),
                    Rotation::Rotate90 => ((2, 3), |x, y| (2 - y, x)),
                    Rotation::Rotate180 => ((3, 2), |x, y| (2 - x, 1 - y)),
                    Rotation::Rotate270 => ((2, 3), |x, y| (y, 1 - x)),
                };
                let mut pixels = Vec::new();
                for y in 0..surface.1 {
                    for x in 0..surface.0 {
                        let (u, v) = seen(x, y);
                        pixels.extend(pixel(output as u8, u, v));
                    }
                }
                let surface = FrameSize::new(surface.0, surface.1);
                let shot = |picture| Shot {
                    surface,
                    rotation,
                    picture,
                };
                let size = surface;
                let now = r.now;
                let full = shot(Picture::Full {
                    size,
                    pixels: pixels.clone(),
                });
                r.pending.draw(output, &full, false, now).unwrap();
                // Again, as a change of the top left pixel of the surface.
                let part = shot(Picture::Partial {
                    moves: Vec::new(),
                    damage: vec![Rect::new(0, 0, 1, 1)],
                    patches: vec![pixels[..4].to_vec()],
                });
                r.pending.draw(output, &part, false, now).unwrap();
            }
            let at = [r.place(0), r.place(1)];
            let (pixels, _) = r.publish().unwrap();
            let size = r.pending.frame().unwrap().arrangement().size();
            for y in 0..size.height {
                for x in 0..size.width {
                    let i = ((y * size.width + x) * 4) as usize;
                    let on =
                        |a: &Rect| (a.x..a.x + a.w).contains(&x) && (a.y..a.y + a.h).contains(&y);
                    let expected = match at.iter().position(on) {
                        Some(o) => pixel(o as u8, x - at[o].x, y - at[o].y),
                        None => [0; 4],
                    };
                    assert_eq!(pixels[i..i + 4], expected, "{rotation:?} {x},{y}");
                }
            }
        }
    }
}

/// The damage of a rotated output is where the change is seen.
#[test]
fn the_damage_of_a_rotated_output_is_turned() {
    for (rotation, seen) in [
        (Rotation::Rotate90, Rect::new(4 + 1, 0, 1, 1)),
        (Rotation::Rotate180, Rect::new(4 + 1, 3, 1, 1)),
        (Rotation::Rotate270, Rect::new(4, 3, 1, 1)),
    ] {
        let upright = FrameSize::new(2, 4);
        let mut r = Rig::with(&[place(0, 0, SIZE), place(4, 0, upright)]);
        r.first_of(0, 5);
        let surface = if rotation == Rotation::Rotate180 {
            upright
        } else {
            SIZE
        };
        let shot = |picture| Shot {
            surface,
            rotation,
            picture,
        };
        let pixels = filled(surface, 1);
        let full = shot(Picture::Full {
            size: surface,
            pixels,
        });
        r.pending.draw(1, &full, false, r.now).unwrap();
        r.publish().unwrap();
        let part = shot(Picture::Partial {
            moves: Vec::new(),
            damage: vec![Rect::new(0, 0, 1, 1)],
            patches: vec![vec![2; 4]],
        });
        r.pending.draw(1, &part, false, r.now).unwrap();
        assert_eq!(r.publish().unwrap().1, [seen], "{rotation:?}");
    }
}
