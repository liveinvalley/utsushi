//! The zlib streams of a connection, for ZRLE and for Tight.
//!
//! [`Pack`] is the trusted interface to zlib, as `Unpack` of `clipboard.rs` is for
//! the other direction. It promises what has gone in and what has come out, and
//! that one step gives a limited number of bytes. No other limit is left to it:
//! [`Stream::pack`] gives up beyond [`MAX_PACKED`].

use vstd::prelude::*;

/// The most bytes that one step gives.
#[verus_verify]
pub const PACK_STEP: usize = 16 * 1024;

/// The most bytes of one rectangle after zlib. Before zlib it has at most 524,320
/// (`utsushi_fb::zrle::MAX_ZRLE`), and zlib adds a few in 10,000 to data that it
/// cannot pack. So this is not reached; if it is, the connection is closed.
#[verus_verify]
pub const MAX_PACKED: usize = 1024 * 1024;

/// What one step of the packer did.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Packed {
    /// The data is read up to this place; call again.
    More(usize),
    /// All of it is read and flushed.
    Done,
    /// Nothing can be packed any more.
    Failed,
}

verus! {

/// One zlib stream that goes on over many rectangles.
pub trait Pack: Sized {
    /// Everything that it has read since it began.
    spec fn taken(&self) -> Seq<u8>;

    /// Everything that it has given since it began.
    spec fn given(&self) -> Seq<u8>;

    /// From what it has given, all that it has read can be unpacked. True after a
    /// flush, and shown by tests with another implementation.
    spec fn flushed(&self) -> bool;

    /// Begins a stream at a level of `utsushi_fb::encoding::zlib_level`. The level
    /// stays for its whole life.
    fn begin(level: u8) -> (r: Self)
        ensures
            r.taken() == Seq::<u8>::empty(),
            r.given() == Seq::<u8>::empty(),
    ;

    /// Packs `data` from byte `from` on, and appends what comes out. When all is
    /// read it flushes.
    fn step(&mut self, data: &[u8], from: usize, out: &mut Vec<u8>) -> (r: Packed)
        requires
            from <= data@.len(),
        ensures
            old(out)@.is_prefix_of(final(out)@),
            final(out)@.len() <= old(out)@.len() + PACK_STEP,
            !(r is Failed) ==> final(self).given() == old(self).given() + final(out)@.skip(
                old(out)@.len() as int,
            ),
            r matches Packed::More(to) ==> {
                &&& from <= to <= data@.len()
                &&& final(self).taken() == old(self).taken() + data@.subrange(
                    from as int,
                    to as int,
                )
                &&& to > from || final(out)@.len() > old(out)@.len()
            },
            r is Done ==> {
                &&& final(self).taken() == old(self).taken() + data@.skip(from as int)
                &&& final(self).flushed()
            },
    ;
}

} // verus!

/// A stream that begins when it is first needed. Once something has gone wrong it
/// stays closed, and with it the connection.
#[verus_verify]
#[derive(Debug)]
pub struct Stream<P> {
    pack: Option<P>,
    open: bool,
}

verus! {

impl<P: Pack> Stream<P> {
    pub closed spec fn is_open(&self) -> bool {
        self.open
    }

    /// All that the packer has given for this stream.
    pub closed spec fn given(&self) -> Seq<u8> {
        match self.pack {
            Some(p) => p.given(),
            None => Seq::empty(),
        }
    }

    /// All that the packer has read for this stream.
    pub closed spec fn taken(&self) -> Seq<u8> {
        match self.pack {
            Some(p) => p.taken(),
            None => Seq::empty(),
        }
    }

    #[allow(clippy::new_without_default)]
    pub fn new() -> (r: Self)
        ensures
            r.is_open(),
            r.given() == Seq::<u8>::empty(),
            r.taken() == Seq::<u8>::empty(),
    {
        Stream { pack: None, open: true }
    }

    /// Packs the data of one rectangle and flushes. False: the stream is of no use
    /// any more, and the connection has to be closed.
    ///
    /// U-4, the packer's half: what is appended is all that the packer has given for
    /// it, and nothing else. U-3: it is limited.
    pub fn pack(&mut self, data: &[u8], level: u8, out: &mut Vec<u8>) -> (r: bool)
        requires
            old(out)@.len() + MAX_PACKED + PACK_STEP <= usize::MAX,
        ensures
            old(out)@.is_prefix_of(final(out)@),
            r ==> old(self).is_open() && final(self).is_open(),
            !r ==> !final(self).is_open(),
            r ==> final(out)@.len() <= old(out)@.len() + MAX_PACKED,
            r ==> final(self).given() == old(self).given() + final(out)@.skip(
                old(out)@.len() as int,
            ),
            r ==> final(self).taken() == old(self).taken() + data@,
    {
        if !self.open {
            return false;
        }
        let mut p = match self.pack.take() {
            Some(p) => p,
            None => P::begin(level),
        };
        let ghost given = old(self).given();
        let ghost taken = old(self).taken();
        let had = out.len();
        let mut from: usize = 0;
        proof {
            assert(given + out@.skip(had as int) =~= given);
            assert(taken + data@.take(0) =~= taken);
        }
        loop
            invariant
                had == old(out)@.len(),
                had + MAX_PACKED + PACK_STEP <= usize::MAX,
                from <= data@.len(),
                old(out)@.is_prefix_of(out@),
                out@.len() <= had + MAX_PACKED,
                p.given() == given + out@.skip(had as int),
                p.taken() == taken + data@.take(from as int),
                given == old(self).given(),
                taken == old(self).taken(),
                old(self).is_open(),
                self.open,
            decreases data@.len() - from + had + MAX_PACKED - out@.len(),
        {
            let ghost before = out@;
            let step = p.step(data, from, out);
            proof {
                assert(old(out)@.is_prefix_of(out@));
                assert(before.skip(had as int) + out@.skip(before.len() as int) =~= out@.skip(
                    had as int,
                ));
            }
            if out.len() - had > MAX_PACKED {
                self.open = false;
                return false;
            }
            match step {
                Packed::More(to) => {
                    proof {
                        assert(data@.take(from as int) + data@.subrange(from as int, to as int)
                            =~= data@.take(to as int));
                    }
                    from = to;
                },
                Packed::Done => {
                    proof {
                        assert(data@.take(from as int) + data@.skip(from as int) =~= data@);
                    }
                    self.pack = Some(p);
                    return true;
                },
                Packed::Failed => {
                    self.open = false;
                    return false;
                },
            }
        }
    }
}

} // verus!
