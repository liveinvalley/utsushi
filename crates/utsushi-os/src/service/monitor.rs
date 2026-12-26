//! M-3 (P3 specifications §9.5): the part of a session's frame that a listener
//! shows, and the pointer in it.

use utsushi_fb::rect::*;
use vstd::prelude::*;

/// Which outputs a listener shows: the key `monitor`.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Monitor {
    All,
    Primary,
    /// 0 is the primary output; the others follow from left to right, then from
    /// top to bottom (P3 specifications §9.2).
    Index(usize),
}

verus! {

/// What `monitor` names: the whole frame, or the place of an output. The primary
/// output is the first in the list.
pub open spec fn named(monitor: Monitor, size: FrameSize, places: Seq<Rect>) -> Option<Rect> {
    match monitor {
        Monitor::All => Some(frame_rect(size)),
        Monitor::Primary => if places.len() > 0 {
            Some(places[0])
        } else {
            None
        },
        Monitor::Index(i) => if i < places.len() {
            Some(places[i as int])
        } else {
            None
        },
    }
}

/// The coordinate `v` of a part that begins at `from` and has `len` pixels, on
/// the frame. Beyond the part it is the part's edge.
pub open spec fn moved(v: u16, from: u32, len: u32) -> int {
    if v < len {
        from + v
    } else {
        from + len - 1
    }
}

} // verus!

/// The part of a frame of `size`, with its outputs at `places`, that a listener
/// shows. `None`: there is no such output. A place that is empty or not inside
/// the frame, which the codec refuses, is none either.
#[verus_spec(r =>
    ensures
        r matches Some(part) ==> {
            &&& named(monitor, size, places@) == Some(part)
            &&& !empty(part)
            &&& inside_frame(part, size)
        },
        r is None ==> (named(monitor, size, places@) matches Some(part) ==> empty(part)
            || !inside_frame(part, size)),
)]
pub fn part(monitor: Monitor, size: FrameSize, places: &[Rect]) -> Option<Rect> {
    let output = match monitor {
        Monitor::All => {
            let whole = size.full();
            return if whole.is_empty() { None } else { Some(whole) };
        }
        Monitor::Primary => 0,
        Monitor::Index(i) => i,
    };
    if output >= places.len() {
        return None;
    }
    let part = places[output];
    if part.is_empty() || !part.is_inside(size) {
        return None;
    }
    Some(part)
}

/// Where in the frame the client points to with `(x, y)` in `part`. RFB can
/// describe no frame with a side above 65 535.
#[verus_spec(r =>
    ensures
        !empty(part) && right(part) <= 65_535 && bottom(part) <= 65_535 ==> {
            &&& r.0 == moved(x, part.x, part.w)
            &&& r.1 == moved(y, part.y, part.h)
            &&& covers(part, r.0 as int, r.1 as int)
        },
)]
pub fn on_frame(part: Rect, x: u16, y: u16) -> (u16, u16) {
    (axis(x, part.x, part.w), axis(y, part.y, part.h))
}

/// See [`moved`].
#[verus_spec(r =>
    ensures
        0 < len && from + len <= 65_535 ==> r == moved(v, from, len),
)]
fn axis(v: u16, from: u32, len: u32) -> u16 {
    let last = len.saturating_sub(1);
    let inside = if (v as u32) < last { v as u32 } else { last };
    let on = from.saturating_add(inside);
    if on > 65_535 { 65_535 } else { on as u16 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: FrameSize = FrameSize::new(100, 50);

    /// The primary output is on the right.
    fn outputs() -> [Rect; 2] {
        [Rect::new(40, 0, 60, 50), Rect::new(0, 10, 40, 30)]
    }

    #[test]
    fn each_value_of_monitor() {
        let part = |monitor| part(monitor, SIZE, &outputs());
        assert_eq!(part(Monitor::All), Some(SIZE.full()));
        assert_eq!(part(Monitor::Primary), Some(outputs()[0]));
        assert_eq!(part(Monitor::Index(0)), Some(outputs()[0]));
        assert_eq!(part(Monitor::Index(1)), Some(outputs()[1]));
        assert_eq!(part(Monitor::Index(2)), None);
    }

    #[test]
    fn a_pointer_stays_in_the_part() {
        let part = outputs()[1];
        assert_eq!(on_frame(part, 0, 0), (0, 10));
        assert_eq!(on_frame(part, 39, 29), (39, 39));
        assert_eq!(on_frame(part, 40, 30), (39, 39));
        assert_eq!(on_frame(part, u16::MAX, u16::MAX), (39, 39));
        assert_eq!(on_frame(outputs()[0], 1, 2), (41, 2));
    }
}
