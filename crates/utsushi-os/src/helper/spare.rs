//! The memory of a picture that has been drawn, kept for the next one.
//!
//! New memory for each picture costs about 11 of the 17 ms that reading a frame of
//! 1920×1080 takes on platform C; the same copy into memory that is there takes
//! 0.7 ms (P5 stage 1 report). So the capture thread keeps **one** buffer: the
//! longest of the last picture. In stage 2 `read_rect` of [`super::capture`] gets
//! the buffer to fill as one more argument, and `read_all` gives this one to the
//! longest rectangle. Their `ensures` stay as they are.
//!
//! What was in the buffer never reaches a new picture: [`Spare::take`] gives it
//! empty, and a picture has exactly the bytes that were read for it
//! (`nothing_lost`).

use super::capture::Picture;
#[cfg(verus_only)]
use super::capture::patch_len;
#[allow(unused_imports)]
use utsushi_fb::rect::*;
use vstd::prelude::*;

/// At most one buffer, of the last picture.
#[verus_verify]
#[derive(Debug, Default)]
pub struct Spare {
    kept: Option<Vec<u8>>,
}

verus! {

/// The buffers of a picture.
pub open spec fn buffers(p: Picture) -> Seq<Vec<u8>> {
    match p {
        Picture::Full { pixels, .. } => seq![pixels],
        Picture::Partial { patches, .. } => patches@,
    }
}

/// None of `buffers` is longer than `i`.
pub open spec fn longest(lengths: Seq<int>, i: int) -> bool {
    &&& 0 <= i < lengths.len()
    &&& forall|k: int| 0 <= k < lengths.len() ==> #[trigger] lengths[k] <= lengths[i]
}

impl Spare {
    /// The length of what is kept.
    pub closed spec fn kept_spec(&self) -> Option<int> {
        match self.kept {
            Some(b) => Some(b@.len() as int),
            None => None,
        }
    }

    pub fn new() -> (r: Self)
        ensures
            r.kept_spec() is None,
    {
        Spare { kept: None }
    }

    /// The memory that is kept, or new memory. It is empty.
    pub fn take(&mut self) -> (r: Vec<u8>)
        ensures
            r@.len() == 0,
            final(self).kept_spec() is None,
    {
        match self.kept.take() {
            Some(mut b) => {
                b.clear();
                b
            },
            None => Vec::new(),
        }
    }

    /// Keeps the longest buffer of a picture that is drawn, and nothing else: also
    /// not what was kept before. So after a whole picture nothing larger than one
    /// picture of this output is kept.
    pub fn keep(&mut self, used: Picture)
        ensures
            final(self).kept_spec() is None <==> buffers(used).len() == 0,
            final(self).kept_spec() matches Some(n) ==> exists|i: int|
                n == (#[trigger] buffers(used)[i])@.len() && longest(
                    buffers(used).map_values(|b: Vec<u8>| b@.len() as int),
                    i,
                ),
    {
        let ghost all = buffers(used);
        let ghost lengths = all.map_values(|b: Vec<u8>| b@.len() as int);
        match used {
            Picture::Full { pixels, .. } => {
                self.kept = Some(pixels);
                proof {
                    assert(longest(lengths, 0));
                    assert(all[0]@.len() == pixels@.len());
                }
            },
            Picture::Partial { mut patches, .. } => {
                if patches.len() == 0 {
                    self.kept = None;
                    return;
                }
                let mut best: usize = 0;
                let mut k: usize = 1;
                while k < patches.len()
                    invariant
                        patches@ == all,
                        1 <= k <= patches@.len(),
                        best < k,
                        forall|i: int|
                            0 <= i < k ==> (#[trigger] all[i])@.len() <= all[best as int]@.len(),
                    decreases patches@.len() - k,
                {
                    if patches[k].len() > patches[best].len() {
                        best = k;
                    }
                    k += 1;
                }
                self.kept = Some(patches.swap_remove(best));
                proof {
                    assert(longest(lengths, best as int));
                    assert(all[best as int]@.len() == self.kept_spec()->0);
                }
            },
        }
    }
}

/// The rectangle that gets the memory: none needs more.
pub fn largest(rects: &Vec<Rect>) -> (r: usize)
    requires
        rects@.len() > 0,
    ensures
        longest(rects@.map_values(|r: Rect| patch_len(r)), r as int),
{
    let mut best: usize = 0;
    let mut k: usize = 1;
    while k < rects.len()
        invariant
            1 <= k <= rects@.len(),
            best < k,
            forall|i: int|
                0 <= i < k ==> patch_len(#[trigger] rects@[i]) <= patch_len(rects@[best as int]),
        decreases rects@.len() - k,
    {
        let (a, b) = (rects[k], rects[best]);
        proof {
            assert(0 <= a.w * a.h <= u32::MAX * u32::MAX && 0 <= b.w * b.h <= u32::MAX * u32::MAX)
                by (nonlinear_arith)
                requires
                    a.w <= u32::MAX,
                    a.h <= u32::MAX,
                    b.w <= u32::MAX,
                    b.h <= u32::MAX,
            ;
            assert(patch_len(a) == 4 * (a.w * a.h)) by (nonlinear_arith)
                requires
                    patch_len(a) == 4 * a.w * a.h,
            ;
            assert(patch_len(b) == 4 * (b.w * b.h)) by (nonlinear_arith)
                requires
                    patch_len(b) == 4 * b.w * b.h,
            ;
        }
        if a.w as u64 * a.h as u64 > b.w as u64 * b.h as u64 {
            best = k;
        }
        k += 1;
    }
    best
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_buffer_comes_back_empty() {
        let mut spare = Spare::new();
        let long = Vec::with_capacity(5000);
        let at = long.as_ptr();
        let patches = vec![
            vec![1; 8],
            {
                let mut b = long;
                b.resize(400, 2);
                b
            },
            vec![3; 12],
        ];
        spare.keep(Picture::Partial {
            moves: vec![],
            damage: vec![],
            patches,
        });
        let b = spare.take();
        assert!(b.is_empty());
        assert_eq!((b.as_ptr(), b.capacity()), (at, 5000));
        assert_eq!(spare.take().capacity(), 0);
    }
}
