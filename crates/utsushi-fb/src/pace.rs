//! When a View is drawn again (P5 instruction §3.5).
//!
//! W-4 is stated by the `ensures` of [`Pace::turn`], and for a whole run by
//! [`lemma_apart`].

use vstd::prelude::*;

/// The times of a View. Its clock is passed in, in milliseconds.
#[verus_verify]
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    /// `update = { mode = "interval", ms }`. `None`: on every change.
    interval: Option<u32>,
    /// When it was last drawn.
    last: Option<u64>,
}

/// What a View does now.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// It is drawn again.
    Draw,
    /// Not before so many milliseconds; a change of the size ends the wait.
    Wait(u64),
    /// Nothing has changed.
    Rest,
}

verus! {

impl Pace {
    pub closed spec fn interval_spec(&self) -> Option<u32> {
        self.interval
    }

    pub closed spec fn last_spec(&self) -> Option<u64> {
        self.last
    }

    /// So many milliseconds have to pass yet.
    pub open spec fn left(&self, now: u64) -> int {
        match (self.interval_spec(), self.last_spec()) {
            (Some(ms), Some(last)) => if now < last {
                // The clock does not go back. If it did, the View waits no longer
                // than one interval.
                ms as int
            } else if now - last < ms {
                ms - (now - last)
            } else {
                0
            },
            _ => 0,
        }
    }

    pub fn new(interval: Option<u32>) -> (r: Self)
        ensures
            r.interval_spec() == interval,
            r.last_spec() is None,
    {
        Self { interval, last: None }
    }

    /// Decides at the time `now`. `changed`: something is pending; `resized`: the
    /// picture has another size than the one last drawn, or none was drawn yet.
    ///
    /// W-4: in interval mode it is drawn only if `ms` have passed since it was last
    /// drawn, or the size has changed. And it is drawn as soon as that is so.
    pub fn turn(&mut self, now: u64, changed: bool, resized: bool) -> (r: Turn)
        ensures
            final(self).interval_spec() == old(self).interval_spec(),
            r is Draw <==> resized || changed && old(self).left(now) == 0,
            r is Draw ==> final(self).last_spec() == Some(now),
            !(r is Draw) ==> final(self).last_spec() == old(self).last_spec(),
            r matches Turn::Wait(ms) ==> changed && ms == old(self).left(now) && ms > 0,
            r is Rest <==> !changed && !resized,
    {
        if !resized {
            if !changed {
                return Turn::Rest;
            }
            if let (Some(ms), Some(last)) = (self.interval, self.last) {
                let ms = ms as u64;
                if now < last {
                    if ms > 0 {
                        return Turn::Wait(ms);
                    }
                } else if now - last < ms {
                    return Turn::Wait(ms - (now - last));
                }
            }
        }
        self.last = Some(now);
        Turn::Draw
    }
}

/// One call of [`Pace::turn`]: the time, whether the size had changed, and whether
/// the View was drawn.
pub struct Call {
    pub now: u64,
    pub resized: bool,
    pub drawn: bool,
}

/// The run of a View: every call finds the state that the one before it left.
pub open spec fn run(p: Seq<Pace>, calls: Seq<Call>) -> bool {
    &&& p.len() == calls.len() + 1
    &&& forall|i: int|
        0 <= i < calls.len() ==> {
            let c = #[trigger] calls[i];
            &&& p[i + 1].interval_spec() == p[i].interval_spec()
            &&& c.drawn ==> p[i + 1].last_spec() == Some(c.now) && (c.resized || p[i].left(c.now)
                == 0)
            &&& !c.drawn ==> p[i + 1].last_spec() == p[i].last_spec()
        }
    // The clock does not go back.
    &&& forall|i: int, j: int|
        0 <= i <= j < calls.len() ==> (#[trigger] calls[i]).now <= (#[trigger] calls[j]).now
}

/// W-4 for a whole run: between call `i` that draws and the next one `j` that does
/// lie at least `ms`, unless the size had changed.
pub proof fn lemma_apart(p: Seq<Pace>, calls: Seq<Call>, ms: u32, i: int, j: int)
    requires
        run(p, calls),
        p[0].interval_spec() == Some(ms),
        0 <= i < j < calls.len(),
        calls[i].drawn,
        calls[j].drawn,
        !calls[j].resized,
        forall|k: int| i < k < j ==> !(#[trigger] calls[k]).drawn,
    ensures
        calls[j].now - calls[i].now >= ms,
{
    lemma_kept(p, calls, i, j);
    assert(calls[i].now <= calls[j].now);
}

proof fn lemma_kept(p: Seq<Pace>, calls: Seq<Call>, i: int, j: int)
    requires
        run(p, calls),
        0 <= i < j < calls.len(),
        calls[i].drawn,
        forall|k: int| i < k < j ==> !(#[trigger] calls[k]).drawn,
    ensures
        p[j].last_spec() == Some(calls[i].now),
        p[j].interval_spec() == p[0].interval_spec(),
    decreases j,
{
    lemma_interval(p, calls, j);
    assert(calls[i].drawn);
    if j > i + 1 {
        lemma_kept(p, calls, i, j - 1);
        assert(!calls[j - 1].drawn);
    }
}

proof fn lemma_interval(p: Seq<Pace>, calls: Seq<Call>, j: int)
    requires
        run(p, calls),
        0 <= j <= calls.len(),
    ensures
        p[j].interval_spec() == p[0].interval_spec(),
    decreases j,
{
    if j > 0 {
        lemma_interval(p, calls, j - 1);
        let c = calls[j - 1];
    }
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn once_in_an_interval() {
        let mut p = Pace::new(Some(1000));
        assert_eq!(p.turn(5, false, true), Turn::Draw);
        assert_eq!(p.turn(6, true, false), Turn::Wait(999));
        assert_eq!(p.turn(900, false, false), Turn::Rest);
        assert_eq!(p.turn(1005, true, false), Turn::Draw);
        assert_eq!(p.turn(1006, false, true), Turn::Draw);
        // Long after the last one, a change is shown at once.
        assert_eq!(p.turn(9000, true, false), Turn::Draw);
    }

    #[test]
    fn on_every_change() {
        let mut p = Pace::new(None);
        assert_eq!(p.turn(5, true, false), Turn::Draw);
        assert_eq!(p.turn(5, true, false), Turn::Draw);
        assert_eq!(p.turn(5, false, false), Turn::Rest);
    }
}
