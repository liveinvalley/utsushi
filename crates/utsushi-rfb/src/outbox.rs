//! What is encoded and not yet written of a connection's updates.
//!
//! U-3 and U-4 (P5 instruction §4.1) are stated by [`Outbox::in_order`] and
//! [`Outbox::bounded`], which every operation keeps. The zlib streams go to the
//! thread that encodes ([`Outbox::lend`]) and come back with one rectangle
//! ([`Outbox::take_back`]). A rectangle that took something from a stream can only
//! be written or end the connection: there is no way to drop it.

use crate::packing::*;
#[cfg(verus_only)]
use crate::update::*;
use crate::update::{Header, push32, write_header};
use vstd::prelude::*;

/// The most rectangles that are encoded and not written, the one in work
/// included.
#[verus_verify]
pub const MAX_HELD: usize = 2;

/// The most bytes of a rectangle with its header: the pixels of Raw (F-9), or the
/// shape of a pointer, which is not sent if it is longer.
#[verus_verify]
pub const MAX_RECTANGLE: usize = 2 * 1024 * 1024 + 4096;

/// The two streams of a connection.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Zrle,
    Tight,
}

verus! {

/// One rectangle as it goes to the client, with its header; or the header of the
/// update.
#[allow(dead_code)] // Three of the fields are for the proof only.
pub struct Encoded {
    bytes: Vec<u8>,
    /// Whose stream it has taken from. The bytes of the stream are the last ones.
    which: Ghost<Option<Which>>,
    from: Ghost<int>,
    /// What its stream had given before it.
    before: Ghost<Seq<u8>>,
}

/// Both streams, on their way to the thread that encodes and back.
pub struct Streams<P> {
    zrle: Stream<P>,
    tight: Stream<P>,
}

/// See the module.
pub struct Outbox<P> {
    /// `None` while they are lent.
    streams: Option<Streams<P>>,
    held: Vec<Encoded>,
    /// What each stream had given when they were lent.
    lent: Ghost<spec_fn(Which) -> Seq<u8>>,
    /// What has been written of each stream.
    sent: Ghost<spec_fn(Which) -> Seq<u8>>,
}

impl Encoded {
    pub closed spec fn bytes_spec(&self) -> Seq<u8> {
        self.bytes@
    }

    /// The bytes that belong to this stream.
    pub closed spec fn of(&self, w: Which) -> Seq<u8> {
        if self.which@ == Some(w) {
            self.bytes@.skip(self.from@)
        } else {
            Seq::empty()
        }
    }

    /// It takes up each stream where `given` ends.
    pub closed spec fn follows(&self, given: spec_fn(Which) -> Seq<u8>) -> bool {
        self.which@ matches Some(w) ==> self.before@ == given(w)
    }

    pub closed spec fn wf(&self) -> bool {
        &&& 0 <= self.from@ <= self.bytes@.len()
        &&& self.bytes@.len() <= MAX_RECTANGLE
    }

    /// The bytes of a rectangle that takes nothing from a stream: Raw, CopyRect, the
    /// pseudo-encodings, and JPEG, fill and short data of Tight. `None` if they are
    /// too many.
    pub fn plain(bytes: Vec<u8>) -> (r: Option<Self>)
        ensures
            r is Some <==> bytes@.len() <= MAX_RECTANGLE,
            r matches Some(e) ==> {
                &&& e.wf()
                &&& e.bytes_spec() == bytes@
                &&& forall|w: Which| #[trigger] e.of(w) == Seq::<u8>::empty()
                &&& forall|given: spec_fn(Which) -> Seq<u8>| #[trigger] e.follows(given)
            },
    {
        if bytes.len() > MAX_RECTANGLE {
            return None;
        }
        Some(Encoded {
                bytes,
                which: Ghost(None),
                from: Ghost(0),
                before: Ghost(Seq::empty()),
            })
    }
}

impl<P: Pack> Streams<P> {
    pub closed spec fn given(&self, w: Which) -> Seq<u8> {
        match w {
            Which::Zrle => self.zrle.given(),
            Which::Tight => self.tight.given(),
        }
    }

    pub open spec fn all_given(&self) -> spec_fn(Which) -> Seq<u8> {
        |w: Which| self.given(w)
    }

    /// Since `given` the streams have gone on by exactly what is in `e`.
    pub open spec fn went_on(
        &self,
        given: spec_fn(Which) -> Seq<u8>,
        e: Option<Encoded>,
    ) -> bool {
        match e {
            Some(e) => {
                &&& e.wf()
                &&& e.follows(given)
                &&& forall|w: Which| #[trigger] self.given(w) == given(w) + e.of(w)
            },
            None => true,
        }
    }

    /// A rectangle of ZRLE: the header, a length of 4 bytes, and `data` packed.
    /// `None`: the connection has to be closed.
    pub fn zrle(&mut self, h: Header, data: &[u8], level: u8) -> (r: Option<Encoded>)
        requires
            h.encoding == utsushi_fb::encoding::ENCODING_ZRLE,
        ensures
            r is Some ==> final(self).went_on(old(self).all_given(), r),
            r matches Some(e) ==> {
                &&& e.bytes_spec().take(12) == header_wire(h)
                &&& forall|len: PixelLengths| #[trigger] body_ok(h, len, e.bytes_spec().skip(12))
            },
    {
        let mut packed: Vec<u8> = Vec::new();
        if !self.zrle.pack(data, level, &mut packed) {
            return None;
        }
        proof {
            assert(packed@.skip(0) =~= packed@);
        }
        let mut bytes: Vec<u8> = Vec::new();
        write_header(h, &mut bytes);
        push32(packed.len() as u32, &mut bytes);
        let ghost head = bytes@;
        append(&mut bytes, &packed);
        proof {
            assert(bytes@ =~= header_wire(h) + be32(packed@.len() as u32) + packed@);
            assert(be32(packed@.len() as u32).len() == 4);
            assert(bytes@.skip(16) =~= packed@);
            assert(bytes@.take(12) =~= header_wire(h));
            let body = bytes@.skip(12);
            assert(body.take(4) =~= be32(packed@.len() as u32));
        }
        let before = Ghost(old(self).given(Which::Zrle));
        let e = Encoded { bytes, which: Ghost(Some(Which::Zrle)), from: Ghost(16), before };
        proof {
            assert forall|w: Which| #[trigger]
                self.given(w) == old(self).given(w) + e.of(w) by {
                assert(old(self).given(w) + Seq::<u8>::empty() =~= old(self).given(w));
            }
        }
        Some(e)
    }

    /// A rectangle of Tight with data for zlib: the header, `head`, a length and
    /// `data` packed.
    pub fn tight(&mut self, h: Header, head: &[u8], data: &[u8], level: u8) -> (r: Option<Encoded>)
        requires
            h.encoding == utsushi_fb::encoding::ENCODING_TIGHT,
            data@.len() >= utsushi_fb::tight::MIN_PACKED,
            1 <= head@.len() <= 1027,
        ensures
            r is Some ==> final(self).went_on(old(self).all_given(), r),
            r matches Some(e) ==> {
                &&& e.bytes_spec().take(12) == header_wire(h)
                &&& e.bytes_spec().skip(12).take(head@.len() as int) == head@
                &&& tight_data_ok(
                    e.bytes_spec().skip(12 + head@.len() as int),
                    data@.len() as int,
                )
            },
    {
        let mut packed: Vec<u8> = Vec::new();
        if !self.tight.pack(data, level, &mut packed) {
            return None;
        }
        proof {
            assert(packed@.skip(0) =~= packed@);
        }
        let mut bytes: Vec<u8> = Vec::new();
        write_header(h, &mut bytes);
        append(&mut bytes, head);
        let ghost start = bytes@;
        utsushi_fb::tight::write_length(packed.len(), &mut bytes);
        let ghost from = bytes@.len();
        let ghost length = bytes@.skip(start.len() as int);
        proof {
            assert(bytes@ =~= start + length);
        }
        append(&mut bytes, &packed);
        proof {
            assert(bytes@ =~= header_wire(h) + head@ + length + packed@);
            assert(bytes@.skip(from as int) =~= packed@);
            assert(bytes@.take(12) =~= header_wire(h));
            assert(bytes@.skip(12).take(head@.len() as int) =~= head@);
            assert(bytes@.skip(12 + head@.len() as int) =~= length + packed@);
        }
        let before = Ghost(old(self).given(Which::Tight));
        let e = Encoded { bytes, which: Ghost(Some(Which::Tight)), from: Ghost(from as int), before };
        proof {
            assert forall|w: Which| #[trigger]
                self.given(w) == old(self).given(w) + e.of(w) by {
                assert(old(self).given(w) + Seq::<u8>::empty() =~= old(self).given(w));
            }
        }
        Some(e)
    }
}

fn append(out: &mut Vec<u8>, more: &[u8])
    requires
        old(out)@.len() + more@.len() <= usize::MAX,
    ensures
        final(out)@ == old(out)@ + more@,
{
    out.extend_from_slice(more);
}

/// The bytes of stream `w` in these rectangles, one after the other.
pub open spec fn held_of(held: Seq<Encoded>, w: Which) -> Seq<u8>
    decreases held.len(),
{
    if held.len() == 0 {
        Seq::empty()
    } else {
        held_of(held.drop_last(), w) + held.last().of(w)
    }
}

pub open spec fn held_bytes(held: Seq<Encoded>) -> int
    decreases held.len(),
{
    if held.len() == 0 {
        0
    } else {
        held_bytes(held.drop_last()) + held.last().bytes_spec().len()
    }
}

impl<P: Pack> Outbox<P> {
    pub closed spec fn held_spec(&self) -> Seq<Encoded> {
        self.held@
    }

    pub closed spec fn sent_spec(&self, w: Which) -> Seq<u8> {
        (self.sent@)(w)
    }

    pub closed spec fn is_lent(&self) -> bool {
        self.streams is None
    }

    /// What the packer had given for stream `w` when the streams were last here.
    pub closed spec fn given_spec(&self, w: Which) -> Seq<u8> {
        match self.streams {
            Some(s) => s.given(w),
            None => (self.lent@)(w),
        }
    }

    pub open spec fn all_given(&self) -> spec_fn(Which) -> Seq<u8> {
        |w: Which| self.given_spec(w)
    }

    /// U-4: what was written of each stream, and then what is held of it, is all
    /// that the packer has given, in order and without a gap.
    pub open spec fn in_order(&self) -> bool {
        forall|w: Which| #[trigger]
            self.given_spec(w) == self.sent_spec(w) + held_of(self.held_spec(), w)
    }

    /// U-3: no more than this is held encoded, however large the frame is. While the
    /// streams are lent there is room for the rectangle that will come back.
    pub open spec fn bounded(&self) -> bool {
        &&& self.held_spec().len() + (if self.is_lent() { 1int } else { 0 }) <= MAX_HELD
        &&& held_bytes(self.held_spec()) <= MAX_HELD * MAX_RECTANGLE
    }

    pub closed spec fn wf(&self) -> bool {
        &&& self.in_order()
        &&& self.bounded()
        &&& forall|i: int| 0 <= i < self.held@.len() ==> (#[trigger] self.held@[i]).wf()
    }

    #[allow(clippy::new_without_default)]
    pub fn new() -> (r: Self)
        ensures
            r.wf(),
            r.in_order(),
            r.bounded(),
            !r.is_lent(),
            r.held_spec().len() == 0,
    {
        let streams = Streams { zrle: Stream::new(), tight: Stream::new() };
        let nothing: Ghost<spec_fn(Which) -> Seq<u8>> = Ghost(|w: Which| Seq::empty());
        let r = Outbox { streams: Some(streams), held: Vec::new(), lent: nothing, sent: nothing };
        proof {
            assert forall|w: Which| #[trigger]
                r.given_spec(w) == r.sent_spec(w) + held_of(r.held_spec(), w) by {
                assert(r.given_spec(w) =~= Seq::<u8>::empty());
                assert(r.sent_spec(w) + held_of(r.held_spec(), w) =~= Seq::<u8>::empty());
            }
        }
        r
    }

    /// Lends the streams for the next rectangle. `None`: they are lent already, or
    /// two rectangles are waiting.
    pub fn lend(&mut self) -> (r: Option<Streams<P>>)
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).in_order(),
            final(self).bounded(),
            final(self).held_spec() == old(self).held_spec(),
            r is Some <==> !old(self).is_lent() && old(self).held_spec().len() < MAX_HELD,
            r is Some ==> final(self).is_lent(),
            forall|w: Which| final(self).sent_spec(w) == old(self).sent_spec(w),
            forall|w: Which| #[trigger]
                final(self).given_spec(w) == old(self).given_spec(w),
            r matches Some(s) ==> forall|w: Which| #[trigger]
                s.given(w) == final(self).given_spec(w),
    {
        if self.held.len() >= MAX_HELD {
            return None;
        }
        match self.streams.take() {
            Some(s) => {
                self.lent = Ghost(|w: Which| s.given(w));
                proof {
                    assert forall|w: Which| #[trigger]
                        self.given_spec(w) == self.sent_spec(w) + held_of(self.held_spec(), w) by {
                        assert(old(self).given_spec(w) == s.given(w));
                    }
                }
                Some(s)
            },
            None => None,
        }
    }

    /// Takes the streams back with the rectangle that they gave.
    pub fn take_back(&mut self, streams: Streams<P>, e: Encoded)
        requires
            old(self).wf(),
            old(self).is_lent(),
            streams.went_on(old(self).all_given(), Some(e)),
        ensures
            final(self).wf(),
            final(self).in_order(),
            final(self).bounded(),
            !final(self).is_lent(),
            final(self).held_spec() == old(self).held_spec().push(e),
            forall|w: Which| final(self).sent_spec(w) == old(self).sent_spec(w),
    {
        self.streams = Some(streams);
        self.held.push(e);
        proof {
            let (a, b) = (old(self).held@, self.held@);
            assert(b.drop_last() =~= a);
            assert forall|w: Which| #[trigger]
                self.given_spec(w) == self.sent_spec(w) + held_of(self.held_spec(), w) by {
                assert(streams.given(w) == (old(self).all_given())(w) + e.of(w));
                assert(old(self).given_spec(w) == old(self).sent_spec(w) + held_of(a, w));
                assert(self.sent_spec(w) + (held_of(a, w) + e.of(w)) =~= (self.sent_spec(w)
                    + held_of(a, w)) + e.of(w));
            }
            lemma_held_bytes(b);
        }
    }

    /// The bytes to write next.
    pub fn first(&self) -> (r: Option<&[u8]>)
        ensures
            match r {
                Some(b) => self.held_spec().len() > 0 && b@ == self.held_spec()[0].bytes_spec(),
                None => self.held_spec().len() == 0,
            },
    {
        if self.held.is_empty() {
            None
        } else {
            Some(self.held[0].bytes.as_slice())
        }
    }

    /// All bytes of [`Self::first`] are written. If that fails, the connection is
    /// closed instead.
    pub fn written(&mut self)
        requires
            old(self).wf(),
            old(self).held_spec().len() > 0,
        ensures
            final(self).wf(),
            final(self).in_order(),
            final(self).bounded(),
            final(self).is_lent() == old(self).is_lent(),
            final(self).held_spec() == old(self).held_spec().skip(1),
            forall|w: Which| #[trigger]
                final(self).sent_spec(w) == old(self).sent_spec(w) + old(
                    self,
                ).held_spec()[0].of(w),
            forall|w: Which| #[trigger]
                final(self).given_spec(w) == old(self).given_spec(w),
    {
        let ghost e = self.held@[0];
        self.held.remove(0);
        let ghost sent = self.sent@;
        self.sent = Ghost(|w: Which| sent(w) + e.of(w));
        proof {
            let (a, b) = (old(self).held@, self.held@);
            assert(b =~= a.skip(1));
            assert forall|w: Which| #[trigger]
                self.given_spec(w) == self.sent_spec(w) + held_of(self.held_spec(), w) by {
                lemma_first(a, w);
                assert(old(self).given_spec(w) == old(self).sent_spec(w) + held_of(a, w));
                assert(sent(w) + (a[0].of(w) + held_of(b, w)) =~= (sent(w) + a[0].of(w)) + held_of(
                    b,
                    w,
                ));
            }
            lemma_held_bytes(b);
            assert(b.len() * MAX_RECTANGLE <= MAX_HELD * MAX_RECTANGLE) by (nonlinear_arith)
                requires
                    b.len() <= MAX_HELD,
            ;
            assert forall|i: int| 0 <= i < b.len() implies (#[trigger] b[i]).wf() by {
                assert(a[i + 1].wf());
            }
        }
    }
}

proof fn lemma_first(held: Seq<Encoded>, w: Which)
    requires
        held.len() > 0,
    ensures
        held_of(held, w) == held[0].of(w) + held_of(held.skip(1), w),
    decreases held.len(),
{
    let rest = held.skip(1);
    if held.len() == 1 {
        assert(held.drop_last() =~= Seq::empty());
        assert(held_of(held.drop_last(), w) =~= Seq::empty());
        assert(held_of(rest, w) =~= Seq::empty());
        assert(held_of(held, w) =~= held[0].of(w) + held_of(rest, w));
    } else {
        lemma_first(held.drop_last(), w);
        assert(held.drop_last().skip(1) =~= rest.drop_last());
        assert(rest.last() == held.last());
        assert(held_of(held, w) =~= held[0].of(w) + held_of(rest, w));
    }
}

proof fn lemma_held_bytes(held: Seq<Encoded>)
    requires
        forall|i: int| 0 <= i < held.len() ==> (#[trigger] held[i]).wf(),
    ensures
        held_bytes(held) <= held.len() * MAX_RECTANGLE,
    decreases held.len(),
{
    if held.len() > 0 {
        lemma_held_bytes(held.drop_last());
        assert(held.last().wf());
        assert(held.len() * MAX_RECTANGLE == (held.len() - 1) * MAX_RECTANGLE + MAX_RECTANGLE)
            by (nonlinear_arith);
    }
}

} // verus!

/// The trait of the packer, tried with the zlib that will stand behind it, and
/// unpacked as a client does.
#[cfg(test)]
mod tests {
    use super::*;
    use miniz_oxide::deflate::core::{
        CompressorOxide, TDEFLFlush, TDEFLStatus, compress, create_comp_flags_from_zip_params,
    };
    use miniz_oxide::inflate::stream::{InflateState, inflate};
    use miniz_oxide::{DataFormat, MZFlush};
    use utsushi_fb::encoding::{ENCODING_TIGHT, ENCODING_ZRLE};
    use utsushi_fb::zrle::MAX_ZRLE;

    /// `full`: the last call filled its buffer. Then the next one may give only what
    /// was left over, without a flush, and still leave room in its own buffer. So
    /// room alone does not mean that all is flushed, as it does with zlib.
    struct Zlib {
        state: Box<CompressorOxide>,
        full: bool,
    }

    impl Pack for Zlib {
        fn begin(level: u8) -> Self {
            let flags = create_comp_flags_from_zip_params(i32::from(level), 15, 0);
            Zlib {
                state: Box::new(CompressorOxide::new(flags)),
                full: false,
            }
        }

        fn step(&mut self, data: &[u8], from: usize, out: &mut Vec<u8>) -> Packed {
            let had = out.len();
            out.resize(had + PACK_STEP, 0);
            let (status, read, written) = compress(
                &mut self.state,
                &data[from..],
                &mut out[had..],
                TDEFLFlush::Sync,
            );
            out.truncate(had + written);
            let after_full = std::mem::replace(&mut self.full, written == PACK_STEP);
            match status {
                TDEFLStatus::Okay if from + read == data.len() && !self.full && !after_full => {
                    Packed::Done
                }
                TDEFLStatus::Okay if read > 0 || written > 0 => Packed::More(from + read),
                _ => Packed::Failed,
            }
        }
    }

    /// Bytes that look random.
    fn noise(seed: &mut u32, n: usize) -> Vec<u8> {
        (0..n)
            .map(|_| {
                *seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (*seed >> 16) as u8
            })
            .collect()
    }

    fn header(encoding: i32) -> Header {
        Header {
            x: 0,
            y: 0,
            width: 2048,
            height: 64,
            encoding,
        }
    }

    /// Unpacks what one rectangle has of a stream. All of it has to come out.
    fn unpack(state: &mut InflateState, mut packed: &[u8], n: usize) -> Vec<u8> {
        let mut out = vec![0; n + 1];
        let mut got = 0;
        while !packed.is_empty() {
            let r = inflate(state, packed, &mut out[got..], MZFlush::None);
            r.status.unwrap();
            packed = &packed[r.bytes_consumed..];
            got += r.bytes_written;
        }
        out.truncate(got);
        out
    }

    #[test]
    fn both_streams_can_be_read_to_the_end_of_every_rectangle() {
        let mut outbox = Outbox::<Zlib>::new();
        let mut seed = 1;
        let mut readers = [(); 2].map(|()| InflateState::new_boxed(DataFormat::Zlib));
        for (i, n) in [12, 1000, MAX_ZRLE, 70_000, 16 * 1024, 1]
            .into_iter()
            .enumerate()
        {
            let mut plain = noise(&mut seed, n);
            if i % 2 == 1 {
                plain.fill(7);
            }
            let mut streams = outbox.lend().unwrap();
            assert!(outbox.lend().is_none());
            let tight = i % 3 == 0;
            let e = if tight {
                let h = header(ENCODING_TIGHT);
                streams.tight(h, &[0], &plain, 1)
            } else {
                streams.zrle(header(ENCODING_ZRLE), &plain, 1)
            };
            outbox.take_back(streams, e.unwrap());
            let bytes = outbox.first().unwrap();
            assert!(bytes.len() <= MAX_RECTANGLE);
            let body = &bytes[12..];
            let packed = if tight {
                let length = body[1..4].iter().take_while(|&&b| b >= 128).count().min(2) + 1;
                &body[1 + length..]
            } else {
                let n = u32::from_be_bytes(body[..4].try_into().unwrap());
                assert_eq!(n as usize, body.len() - 4);
                &body[4..]
            };
            let got = unpack(&mut readers[usize::from(tight)], packed, n);
            let differs = got.iter().zip(&plain).position(|(a, b)| a != b);
            assert!(
                got == plain,
                "{i}: {n} bytes, {} came, differs at {differs:?}",
                got.len()
            );
            outbox.written();
        }
    }
}
