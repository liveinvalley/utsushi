//! zlib for ZRLE and for Tight.
//!
//! [`Pack`] is the trusted interface to zlib, as `Unpack` of `clipboard.rs` is for
//! the other direction. It promises what has gone in and what has come out, that
//! one step gives a limited number of bytes, and that a packer which began apart
//! never points back to what came before it. No other limit is left to it: [`pack`]
//! gives up beyond [`MAX_PACKED`].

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

/// One packer. It may go on over many rectangles.
pub trait Pack: Sized {
    /// Everything that it has read since it began.
    spec fn taken(&self) -> Seq<u8>;

    /// Everything that it has given since it began.
    spec fn given(&self) -> Seq<u8>;

    /// From what it has given, all that it has read can be unpacked. True after a
    /// flush, and shown by tests with another implementation.
    spec fn flushed(&self) -> bool;

    /// What it gives has no zlib header and refers to nothing before it. So, once
    /// flushed, it can be read after anything else that was flushed, in any zlib
    /// stream that has begun (RFC 1951 §2: a block may end at a byte, and a
    /// distance reaches no further back than the packer has looked). Shown by tests
    /// with another implementation.
    spec fn apart(&self) -> bool;

    /// Begins a zlib stream at a level of `utsushi_fb::encoding::zlib_level`. The
    /// level stays for the whole life of the packer.
    fn begin(level: u8) -> (r: Self)
        ensures
            r.taken() == Seq::<u8>::empty(),
            r.given() == Seq::<u8>::empty(),
            !r.apart(),
    ;

    /// Begins a part that can be put into a stream that has begun already.
    fn begin_apart(level: u8) -> (r: Self)
        ensures
            r.taken() == Seq::<u8>::empty(),
            r.given() == Seq::<u8>::empty(),
            r.apart(),
    ;

    /// Packs `data` from byte `from` on, and appends what comes out. When all is
    /// read it flushes.
    fn step(&mut self, data: &[u8], from: usize, out: &mut Vec<u8>) -> (r: Packed)
        requires
            from <= data@.len(),
        ensures
            final(self).apart() == old(self).apart(),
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

/// Packs the data of one rectangle and flushes. False: the packer is of no use
/// any more, and the connection has to be closed.
///
/// U-4, the packer's half: what is appended is all that the packer has given for
/// it, and nothing else. U-3: it is limited.
pub fn pack<P: Pack>(p: &mut P, data: &[u8], out: &mut Vec<u8>) -> (r: bool)
    requires
        old(out)@.len() + MAX_PACKED + PACK_STEP <= usize::MAX,
    ensures
        final(p).apart() == old(p).apart(),
        old(out)@.is_prefix_of(final(out)@),
        r ==> {
            &&& final(out)@.len() <= old(out)@.len() + MAX_PACKED
            &&& final(p).given() == old(p).given() + final(out)@.skip(old(out)@.len() as int)
            &&& final(p).taken() == old(p).taken() + data@
            &&& final(p).flushed()
        },
{
    let ghost given = old(p).given();
    let ghost taken = old(p).taken();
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
            p.apart() == old(p).apart(),
            p.given() == given + out@.skip(had as int),
            p.taken() == taken + data@.take(from as int),
            given == old(p).given(),
            taken == old(p).taken(),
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
                return true;
            },
            Packed::Failed => {
                return false;
            },
        }
    }
}

} // verus!
