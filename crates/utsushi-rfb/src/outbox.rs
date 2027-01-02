//! What is encoded, or being encoded, and not yet written of a connection's updates.
//!
//! U-3 and U-4 (P5 instruction §4.1) are stated by [`Outbox::bounded`] and
//! [`Outbox::in_order`], which every operation keeps. [`Outbox::lend`] opens a slot
//! for the next rectangle and gives a [`Ticket`] to the thread that encodes it. What
//! the thread makes of it ([`Done`]) goes into that slot, whenever it comes
//! ([`Outbox::take_back`]). So several are encoded at once, and they are written in
//! the order of the slots. A rectangle that took something from a stream can only be
//! written or end the connection: there is no way to drop it.
//!
//! Who asks for a slot says how the rectangle joins its stream ([`Need`]); `lend`
//! sees to it that the client can read it there, and resets a stream of Tight where
//! that is needed.

use crate::order::*;
use crate::packing::*;
#[cfg(verus_only)]
use crate::server::rectangle_ok;
#[cfg(verus_only)]
use crate::update::*;
use crate::update::{Header, push32, write_header};
use utsushi_fb::frame::FrameRef;
use utsushi_fb::pixel::ValidPixelFormat;
#[allow(unused_imports)]
use utsushi_fb::rect::*;
use utsushi_fb::tight::{MIN_PACKED, Parts};
use vstd::prelude::*;

/// The most rectangles that are encoded and not written, those in work included. More
/// than are encoded at once: pieces differ in size, and the small ones that are done wait
/// for a large one before them. Without room for more the threads would wait too.
#[verus_verify]
pub const MAX_HELD: usize = 6;

/// The most bytes of a rectangle with its header: the pixels of Raw (F-9), or the
/// shape of a pointer, which is not sent if it is longer.
#[verus_verify]
pub const MAX_RECTANGLE: usize = 2 * 1024 * 1024 + 4096;

/// What a rectangle needs of the zlib streams.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Nothing,
    /// Every rectangle of ZRLE but the first is packed apart, so any number of them
    /// can be in work at once.
    Zrle,
    /// One of the four streams. Without `alone` it goes on where the last one
    /// stopped, so there is one in work at a time. With it, it begins the stream
    /// anew and nothing goes on after it; any number of these can be in work.
    Tight {
        stream: u8,
        alone: bool,
    },
}

verus! {

/// One rectangle as it goes to the client, with its header; or the header of the
/// update.
pub struct Encoded {
    bytes: Vec<u8>,
    /// What it has of a stream: the last bytes of it.
    #[allow(dead_code)]
    item: Ghost<Item>,
}

/// Where the packer of a stream of Tight is.
enum Home<P> {
    /// The stream has not begun.
    New,
    Kept(P),
    /// The stream has begun, and no packer can go on with it.
    Gone,
    /// With a thread that encodes.
    Lent,
}

enum Work<P> {
    Plain,
    Zrle { first: bool },
    Tight { stream: u8, reset: bool, packer: Option<P>, alone: bool },
}

/// Leave to encode one rectangle, with what it takes.
pub struct Ticket<P> {
    slot: u64,
    level: u8,
    work: Work<P>,
}

/// What a thread has made of a [`Ticket`].
pub struct Done<P> {
    slot: u64,
    e: Encoded,
    /// A stream of Tight, and its packer.
    back: Option<(u8, Home<P>)>,
    /// The ticket asked for this.
    #[allow(dead_code)]
    asked: Ghost<Item>,
}

/// See the module.
pub struct Outbox<P> {
    /// How many slots were written and closed: the number of the first one here.
    first: u64,
    /// `None`: in work.
    slots: Vec<Option<Encoded>>,
    /// A rectangle of ZRLE has been asked for.
    zrle: bool,
    tight: Vec<Home<P>>,
    /// Every slot there has been.
    #[allow(dead_code)]
    log: Ghost<Log>,
    /// The slot that each lent packer is for.
    #[allow(dead_code)]
    lent: Ghost<Seq<int>>,
}

impl Encoded {
    pub closed spec fn bytes_spec(&self) -> Seq<u8> {
        self.bytes@
    }

    pub closed spec fn item_spec(&self) -> Item {
        self.item@
    }

    /// It is not too long, and its data is really in it.
    pub closed spec fn wf(&self) -> bool {
        &&& self.bytes@.len() <= MAX_RECTANGLE
        &&& match self.item@ {
            Item::Nothing => true,
            Item::Awaited { .. } => false,
            Item::Data(c) => c.bytes.is_suffix_of(self.bytes@),
        }
    }
}

impl<P: Pack> Ticket<P> {
    pub closed spec fn slot_spec(&self) -> int {
        self.slot as int
    }

    pub closed spec fn item_spec(&self) -> Item {
        match self.work {
            Work::Plain => Item::Nothing,
            Work::Zrle { first } => Item::Awaited {
                which: Which::Zrle,
                how: if first { How::Begins { reset: false } } else { How::Apart },
                before: Seq::empty(),
            },
            Work::Tight { stream, reset, packer, .. } => Item::Awaited {
                which: Which::Tight(stream),
                how: if packer is Some { How::Follows } else { How::Begins { reset } },
                before: match packer {
                    Some(p) => p.given(),
                    None => Seq::empty(),
                },
            },
        }
    }

    /// The stream whose packer comes back.
    pub closed spec fn keeps(&self) -> Option<int> {
        match self.work {
            Work::Tight { stream, alone: false, .. } => Some(stream as int),
            _ => None,
        }
    }

    pub closed spec fn wf(&self) -> bool {
        self.work matches Work::Tight { stream, reset, packer, alone } ==> stream < 4 && (
        packer is Some ==> !reset && !alone && !packer->0.apart())
    }

    /// The bytes of a rectangle that takes nothing from a stream: Raw, CopyRect, the
    /// pseudo-encodings, and JPEG, fill and short data of Tight. `None`: they are too
    /// many, or the ticket is for ZRLE, where data always comes.
    pub fn plain(self, bytes: Vec<u8>) -> (r: Option<Done<P>>)
        requires
            self.wf(),
        ensures
            r matches Some(d) ==> d.is_for(self) && d.bytes_spec() == bytes@,
    {
        if bytes.len() > MAX_RECTANGLE {
            return None;
        }
        let asked = Ghost(self.item_spec());
        let back = match self.work {
            Work::Plain => None,
            Work::Zrle { .. } => return None,
            Work::Tight { alone: true, .. } => None,
            Work::Tight { stream, packer: Some(p), .. } => Some((stream, Home::Kept(p))),
            Work::Tight { stream, reset, .. } => Some(
                (stream, if reset { Home::Gone } else { Home::New }),
            ),
        };
        Some(Done { slot: self.slot, e: Encoded { bytes, item: Ghost(Item::Nothing) }, back, asked })
    }

    /// A rectangle of ZRLE: the header, a length of 4 bytes, and `data` packed.
    /// `None`: the connection has to be closed.
    pub fn zrle(self, h: Header, data: &[u8]) -> (r: Option<Done<P>>)
        requires
            self.wf(),
            h.encoding == utsushi_fb::encoding::ENCODING_ZRLE,
        ensures
            r matches Some(d) ==> {
                &&& d.is_for(self)
                &&& forall|len: PixelLengths| #[trigger] rectangle_ok(h, len, d.bytes_spec())
            },
    {
        let asked = Ghost(self.item_spec());
        let first = match self.work {
            Work::Zrle { first } => first,
            _ => return None,
        };
        let mut p = if first { P::begin(self.level) } else { P::begin_apart(self.level) };
        let mut packed: Vec<u8> = Vec::new();
        if !pack(&mut p, data, &mut packed) {
            return None;
        }
        let mut bytes: Vec<u8> = Vec::new();
        write_header(h, &mut bytes);
        push32(packed.len() as u32, &mut bytes);
        append(&mut bytes, &packed);
        proof {
            assert(packed@.skip(0) =~= packed@);
            assert(Seq::<u8>::empty() + packed@ =~= packed@);
            // All that this packer has given.
            assert(p.given() == packed@ && p.apart() == !first && p.flushed());
            assert(bytes@ =~= header_wire(h) + be32(packed@.len() as u32) + packed@);
            assert(be32(packed@.len() as u32).len() == 4);
            assert(bytes@.skip(16) =~= packed@);
            assert(bytes@.take(12) =~= header_wire(h));
            let body = bytes@.skip(12);
            assert(body.take(4) =~= be32(packed@.len() as u32));
        }
        let item = Ghost(
            Item::Data(
                Chunk {
                    which: Which::Zrle,
                    how: if first { How::Begins { reset: false } } else { How::Apart },
                    before: Seq::empty(),
                    bytes: packed@,
                },
            ),
        );
        Some(Done { slot: self.slot, e: Encoded { bytes, item }, back: None, asked })
    }

    /// The rectangle `r` of the frame as Tight without JPEG, with its header.
    pub fn tight(
        self,
        h: Header,
        frame: &FrameRef<'_>,
        r: Rect,
        format: &ValidPixelFormat,
        room: &mut utsushi_fb::tight::Room,
    ) -> (done: Option<Done<P>>)
        requires
            self.wf(),
            h.encoding == utsushi_fb::encoding::ENCODING_TIGHT,
            h.width == r.w,
            h.height == r.h,
            !empty(r),
            inside_frame(r, frame.size_spec()),
            r.w <= utsushi_fb::pieces::MAX_PIECE_WIDTH,
            r.h <= utsushi_fb::pieces::CELL,
        ensures
            done matches Some(d) ==> {
                &&& d.is_for(self)
                &&& forall|len: PixelLengths|
                    len.tpixel == utsushi_fb::wire::tpixel_len(format.format_spec())
                        ==> #[trigger] rectangle_ok(h, len, d.bytes_spec())
            },
    {
        let (stream, reset) = match &self.work {
            Work::Tight { stream, reset, .. } => (*stream, *reset),
            _ => return None,
        };
        let parts = utsushi_fb::tight::encode(frame, r, format, stream, reset, room);
        proof {
            lemma_fit(parts.head@, parts.data@, r, h, *frame, format);
        }
        let mut bytes: Vec<u8> = Vec::new();
        write_header(h, &mut bytes);
        append(&mut bytes, &parts.head);
        if parts.data.len() < MIN_PACKED {
            append(&mut bytes, &parts.data);
            proof {
                let body = bytes@.skip(12);
                assert(bytes@.take(12) =~= header_wire(h));
                assert(body =~= parts.head@ + parts.data@);
                assert(tight_data_ok(parts.data@, parts.data@.len() as int));
            }
            let done = self.plain(bytes);
            room.take_back(parts.data);
            return done;
        }
        let done = self.through_zlib(h, &parts, bytes, Ghost(format));
        room.take_back(parts.data);
        done
    }

    /// The second half of [`Self::tight`]: a length and the data packed.
    #[allow(unused_variables)] // Some are for the proof only.
    fn through_zlib(
        self,
        h: Header,
        parts: &Parts,
        mut bytes: Vec<u8>,
        Ghost(format): Ghost<&ValidPixelFormat>,
    ) -> (done: Option<Done<P>>)
        requires
            self.wf(),
            h.encoding == utsushi_fb::encoding::ENCODING_TIGHT,
            bytes@ == header_wire(h) + parts.head@,
            header_wire(h).len() == 12,
            1 <= parts.head@.len() <= 1027,
            parts.data@.len() >= MIN_PACKED,
            fit(parts.head@, parts.data@.len() as int, h, format),
        ensures
            done matches Some(d) ==> {
                &&& d.is_for(self)
                &&& forall|len: PixelLengths|
                    len.tpixel == utsushi_fb::wire::tpixel_len(format.format_spec())
                        ==> #[trigger] rectangle_ok(h, len, d.bytes_spec())
            },
    {
        let asked = Ghost(self.item_spec());
        let (stream, reset, packer, alone) = match self.work {
            Work::Tight { stream, reset, packer, alone } => (stream, reset, packer, alone),
            _ => return None,
        };
        let ghost follows = packer is Some;
        let mut p = match packer {
            Some(p) => p,
            None => P::begin(self.level),
        };
        let ghost before = p.given();
        let mut packed: Vec<u8> = Vec::new();
        if !pack(&mut p, &parts.data, &mut packed) {
            return None;
        }
        let ghost start = bytes@;
        utsushi_fb::tight::write_length(packed.len(), &mut bytes);
        let ghost from = bytes@.len();
        let ghost length = bytes@.skip(start.len() as int);
        proof {
            assert(bytes@ =~= start + length);
        }
        append(&mut bytes, &packed);
        proof {
            assert(packed@.skip(0) =~= packed@);
            assert(Seq::<u8>::empty() + packed@ =~= packed@);
            assert(bytes@.skip(from as int) =~= packed@);
            assert(bytes@.take(12) =~= header_wire(h));
            assert(bytes@.skip(12) =~= parts.head@ + (length + packed@));
            assert(length + packed@ =~= bytes@.skip(start.len() as int));
            assert((length + packed@).len() == length.len() + packed@.len());
            lemma_length_read(length, packed@);
            assert(tight_data_ok(length + packed@, parts.data@.len() as int));
        }
        let item = Ghost(
            Item::Data(
                Chunk {
                    which: Which::Tight(stream),
                    how: if follows { How::Follows } else { How::Begins { reset } },
                    before,
                    bytes: packed@,
                },
            ),
        );
        let back = if alone { None } else { Some((stream, Home::Kept(p))) };
        Some(Done { slot: self.slot, e: Encoded { bytes, item }, back, asked })
    }
}

/// The first bytes of a rectangle of Tight ask for `n` bytes of data before zlib.
pub open spec fn fit(head: Seq<u8>, n: int, h: Header, format: &ValidPixelFormat) -> bool {
    forall|data: Seq<u8>| #[trigger] tight_data_ok(data, n) ==> tight_ok(
        head + data,
        h.width as int,
        h.height as int,
        utsushi_fb::wire::tpixel_len(format.format_spec()) as int,
    )
}

proof fn lemma_fit(
    head: Seq<u8>,
    data: Seq<u8>,
    r: Rect,
    h: Header,
    frame: FrameRef,
    format: &ValidPixelFormat,
)
    requires
        h.width == r.w,
        h.height == r.h,
        utsushi_fb::tight::reads(
            head,
            data,
            r.w as int,
            r.h as int,
            utsushi_fb::wire::tpixel_len(format.format_spec()),
            utsushi_fb::wire::tpixels_of(
                utsushi_fb::wire::image_of(frame),
                r,
                format.format_spec(),
            ),
        ),
    ensures
        fit(head, data.len() as int, h, format),
{
    assert forall|d: Seq<u8>| #[trigger] tight_data_ok(d, data.len() as int) implies tight_ok(
        head + d,
        h.width as int,
        h.height as int,
        utsushi_fb::wire::tpixel_len(format.format_spec()) as int,
    ) by {
        let b = head + d;
        assert(b[0] == head[0]);
        assert(b.skip(head.len() as int) =~= d);
        if data.len() == 0 {
            assert(d.len() == 0);
        }
    }
}

/// A length is read the same with something after it.
pub proof fn lemma_length_read(length: Seq<u8>, rest: Seq<u8>)
    requires
        utsushi_fb::tight::length_read(length) is Some,
    ensures
        utsushi_fb::tight::length_read(length + rest) == utsushi_fb::tight::length_read(length),
{
    let b = length + rest;
    assert(forall|i: int| 0 <= i < length.len() ==> b[i] == length[i]);
}

/// The packer that comes back for stream `s` with `item` has given just that since
/// it was lent.
spec fn back_ok<P: Pack>(asked: Item, item: Item, s: u8, home: Home<P>) -> bool {
    &&& s < 4
    &&& match asked {
        Item::Awaited { which, how, before } => {
            &&& which == Which::Tight(s)
            &&& !(how is Apart)
            &&& match home {
                Home::New => item is Nothing && how == (How::Begins { reset: false }),
                Home::Kept(p) => !p.apart() && match item {
                    Item::Data(c) => p.given() == c.before + c.bytes,
                    _ => how is Follows && p.given() == before,
                },
                Home::Gone => true,
                Home::Lent => false,
            }
        },
        _ => false,
    }
}

impl<P: Pack> Done<P> {
    pub closed spec fn slot_spec(&self) -> int {
        self.slot as int
    }

    pub closed spec fn bytes_spec(&self) -> Seq<u8> {
        self.e.bytes_spec()
    }

    pub closed spec fn item_spec(&self) -> Item {
        self.e.item_spec()
    }

    pub closed spec fn asked_spec(&self) -> Item {
        self.asked@
    }

    pub closed spec fn keeps(&self) -> Option<int> {
        match self.back {
            Some((s, _)) => Some(s as int),
            None => None,
        }
    }

    /// What is in it is what was asked for, and the packer that comes back has given
    /// just that since it was lent.
    pub closed spec fn wf(&self) -> bool {
        &&& self.e.wf()
        &&& answers(self.asked@, self.e.item@)
        &&& match self.back {
            Some((s, home)) => back_ok(self.asked@, self.e.item@, s, home),
            None => true,
        }
    }

    pub open spec fn is_for(&self, ticket: Ticket<P>) -> bool {
        &&& self.wf()
        &&& self.slot_spec() == ticket.slot_spec()
        &&& self.asked_spec() == ticket.item_spec()
        &&& self.keeps() == ticket.keeps()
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

/// The bytes that are encoded in these slots.
pub open spec fn held_bytes(slots: Seq<Option<Encoded>>) -> int
    decreases slots.len(),
{
    if slots.len() == 0 {
        0
    } else {
        held_bytes(slots.drop_last()) + match slots.last() {
            Some(e) => e.bytes_spec().len() as int,
            None => 0,
        }
    }
}

/// The packer at `home` can go on with its stream.
spec fn home_ok<P: Pack>(log: Log, s: int, home: Home<P>, lent: int, first: int) -> bool {
    let w = Which::Tight(s as u8);
    match home {
        Home::New => run_of(log, w) is New,
        Home::Kept(p) => run_of(log, w) == Run::Open(p.given()) && !p.apart(),
        Home::Gone => true,
        Home::Lent => {
            &&& first <= lent < log.len()
            &&& log[lent] is Awaited
            &&& about(log[lent], w)
            &&& forall|j: int| lent < j < log.len() ==> !about(#[trigger] log[j], w)
        },
    }
}

/// What slot `i` holds is what the log has for it.
spec fn slot_ok(slot: Option<Encoded>, item: Item) -> bool {
    match slot {
        Some(e) => e.wf() && e.item@ == item,
        None => !(item is Data),
    }
}

impl<P: Pack> Outbox<P> {
    pub closed spec fn slots_spec(&self) -> Seq<Option<Encoded>> {
        self.slots@
    }

    /// One item for every rectangle since the connection began.
    pub closed spec fn log_spec(&self) -> Log {
        self.log@
    }

    /// As many of them are written.
    pub closed spec fn written_spec(&self) -> int {
        self.first as int
    }

    /// U-4: what is written of each stream, and then what is held of it, is read by
    /// the client as it was packed, in order and without a gap ([`valid`]). What is
    /// written are the first items of the log; the slots have the others.
    pub open spec fn in_order(&self) -> bool {
        &&& valid(self.log_spec())
        &&& self.log_spec().len() == self.written_spec() + self.slots_spec().len()
        &&& forall|i: int|
            0 <= i < self.slots_spec().len() ==> ((#[trigger] self.slots_spec()[i]) matches Some(e)
                ==> e.item_spec() == self.log_spec()[self.written_spec() + i])
    }

    /// U-3: no more than this is held encoded, however large the frame is, and there
    /// is room for what is in work.
    pub open spec fn bounded(&self) -> bool {
        &&& self.slots_spec().len() <= MAX_HELD
        &&& held_bytes(self.slots_spec()) <= MAX_HELD * MAX_RECTANGLE
    }

    pub closed spec fn wf(&self) -> bool {
        &&& self.in_order()
        &&& self.bounded()
        &&& self.first + self.slots@.len() <= u64::MAX
        &&& self.tight@.len() == 4
        &&& self.lent@.len() == 4
        &&& forall|i: int|
            0 <= i < self.slots@.len() ==> slot_ok(#[trigger] self.slots@[i], self.log@[self.first
                + i])
        &&& forall|s: int|
            0 <= s < 4 ==> home_ok(
                self.log@,
                s,
                #[trigger] self.tight@[s],
                self.lent@[s],
                self.first as int,
            )
        &&& if self.zrle {
            run_of(self.log@, Which::Zrle) is Open || run_of(self.log@, Which::Zrle) is Apart
        } else {
            run_of(self.log@, Which::Zrle) is New
        }
    }

    /// Slot `slot` is in work, and waits for this.
    pub closed spec fn awaits(&self, slot: int, asked: Item, keeps: Option<int>) -> bool {
        &&& self.first <= slot < self.log@.len()
        &&& self.slots@[slot - self.first] is None
        &&& self.log@[slot] == asked
        &&& match keeps {
            Some(s) => 0 <= s < 4 && self.tight@[s] is Lent && self.lent@[s] == slot,
            None => forall|s: int|
                0 <= s < 4 && #[trigger] self.tight@[s] is Lent ==> self.lent@[s] != slot,
        }
    }

    #[allow(clippy::new_without_default)]
    pub fn new() -> (r: Self)
        ensures
            r.wf(),
            r.in_order(),
            r.bounded(),
            r.slots_spec().len() == 0,
    {
        let tight: Vec<Home<P>> = vec![Home::New, Home::New, Home::New, Home::New];
        Outbox {
            first: 0,
            slots: Vec::new(),
            zrle: false,
            tight,
            log: Ghost(Seq::empty()),
            lent: Ghost(Seq::new(4, |s: int| 0int)),
        }
    }

    /// Opens the next slot. `None`: there is no room, or the packer that it needs is
    /// with another thread.
    pub fn lend(&mut self, need: Need, level: u8) -> (r: Option<Ticket<P>>)
        requires
            old(self).wf(),
            need matches Need::Tight { stream, .. } ==> stream < 4,
        ensures
            final(self).wf(),
            final(self).in_order(),
            final(self).bounded(),
            final(self).written_spec() == old(self).written_spec(),
            r is None ==> final(self).log_spec() == old(self).log_spec(),
            r is None ==> final(self).slots_spec() == old(self).slots_spec(),
            r matches Some(t) ==> {
                &&& t.wf()
                &&& final(self).log_spec() == old(self).log_spec().push(t.item_spec())
                &&& final(self).slots_spec() == old(self).slots_spec().push(None)
                &&& final(self).awaits(t.slot_spec(), t.item_spec(), t.keeps())
            },
            // The others go on.
            forall|slot: int, asked: Item, keeps: Option<int>|
                old(self).awaits(slot, asked, keeps) ==> #[trigger] final(self).awaits(
                    slot,
                    asked,
                    keeps,
                ),
    {
        if self.slots.len() >= MAX_HELD || self.first >= u64::MAX - MAX_HELD as u64 {
            return None;
        }
        let slot = self.first + self.slots.len() as u64;
        let work = match need {
            Need::Nothing => Work::Plain,
            Need::Zrle => {
                let first = !self.zrle;
                self.zrle = true;
                Work::Zrle { first }
            },
            Need::Tight { stream, alone } => {
                let s = stream as usize;
                if let Home::Lent = self.tight[s] {
                    return None;
                }
                let mut home = if alone { Home::Gone } else { Home::Lent };
                self.tight.set_and_swap(s, &mut home);
                proof {
                    if !alone {
                        self.lent@ = self.lent@.update(s as int, slot as int);
                    }
                }
                let (packer, reset) = match home {
                    Home::New => (None, false),
                    Home::Kept(p) => if alone { (None, true) } else { (Some(p), false) },
                    _ => (None, true),
                };
                Work::Tight { stream, reset, packer, alone }
            },
        };
        let ticket = Ticket { slot, level, work };
        self.slots.push(None);
        proof {
            let (log, item) = (self.log@, ticket.item_spec());
            lemma_push(log, item);
            self.log@ = log.push(item);
            lemma_held_bytes(self.slots@);
            let (a, b) = (old(self), *self);
            assert forall|i: int| 0 <= i < b.slots@.len() implies slot_ok(
                #[trigger] b.slots@[i],
                b.log@[b.first + i],
            ) by {
                if i < a.slots@.len() {
                    assert(slot_ok(a.slots@[i], a.log@[a.first + i]));
                }
            }
            assert forall|s: int| 0 <= s < 4 implies home_ok(
                b.log@,
                s,
                #[trigger] b.tight@[s],
                b.lent@[s],
                b.first as int,
            ) by {
                assert(home_ok(a.log@, s, a.tight@[s], a.lent@[s], a.first as int));
            }
            assert forall|k: int, asked: Item, keeps: Option<int>|
                a.awaits(k, asked, keeps) implies #[trigger] b.awaits(k, asked, keeps) by {
                assert(a.slots@[k - a.first] is None);
                match keeps {
                    Some(s) => {
                        assert(a.tight@[s] is Lent);
                    },
                    None => {
                        assert forall|s: int| 0 <= s < 4 && #[trigger]
                            b.tight@[s] is Lent implies b.lent@[s] != k by {
                            if a.tight@[s] is Lent {
                            }
                        }
                    },
                }
            }
        }
        Some(ticket)
    }

    /// Puts a rectangle into its slot.
    pub fn take_back(&mut self, done: Done<P>)
        requires
            old(self).wf(),
            done.wf(),
            old(self).awaits(done.slot_spec(), done.asked_spec(), done.keeps()),
        ensures
            final(self).wf(),
            final(self).in_order(),
            final(self).bounded(),
            final(self).written_spec() == old(self).written_spec(),
            final(self).log_spec() == old(self).log_spec().update(
                done.slot_spec(),
                done.item_spec(),
            ),
            final(self).slots_spec().len() == old(self).slots_spec().len(),
            final(self).slots_spec()[done.slot_spec() - old(self).written_spec()] matches Some(e)
                && e.bytes_spec() == done.bytes_spec(),
            forall|slot: int, asked: Item, keeps: Option<int>|
                slot != done.slot_spec() && old(self).awaits(slot, asked, keeps)
                    ==> #[trigger] final(self).awaits(slot, asked, keeps),
    {
        let ghost (k, asked, new) = (done.slot as int, done.asked@, done.e.item@);
        let ghost keeps = done.keeps();
        let ghost came = done.back;
        let i = (done.slot - self.first) as usize;
        self.slots.set(i, Some(done.e));
        if let Some((s, home)) = done.back {
            self.tight.set(s as usize, home);
        }
        proof {
            let (a, log) = (old(self), old(self).log@);
            let changed = log.update(k, new);
            self.log@ = changed;
            let b = *self;
            lemma_answered(log, k, new);
            lemma_held_bytes(b.slots@);
            assert(allows_less(run_of(log, Which::Zrle), run_of(changed, Which::Zrle)));
            assert forall|j: int| 0 <= j < b.slots@.len() implies slot_ok(
                #[trigger] b.slots@[j],
                b.log@[b.first + j],
            ) by {
                assert(slot_ok(a.slots@[j], a.log@[a.first + j]));
            }
            assert forall|s: int| 0 <= s < 4 implies home_ok(
                b.log@,
                s,
                #[trigger] b.tight@[s],
                b.lent@[s],
                b.first as int,
            ) by {
                let w = Which::Tight(s as u8);
                assert(home_ok(a.log@, s, a.tight@[s], a.lent@[s], a.first as int));
                assert(allows_less(run_of(log, w), run_of(changed, w)));
                if keeps == Some(s) {
                    lemma_item(log, k);
                    assert(changed.take(k) =~= log.take(k));
                    assert forall|j: int| k < j < changed.len() implies !about(
                        #[trigger] changed[j],
                        w,
                    ) by {
                        assert(!about(log[j], w));
                    }
                    lemma_last(changed, k, w);
                    assert(Seq::<u8>::empty() + new->Data_0.bytes =~= new->Data_0.bytes);
                } else if a.tight@[s] is Lent {
                    assert(a.lent@[s] != k);
                }
            }
            assert forall|slot: int, other: Item, of: Option<int>|
                slot != k && a.awaits(slot, other, of) implies #[trigger] b.awaits(
                slot,
                other,
                of,
            ) by {
                assert(a.slots@[slot - a.first] is None);
                if let Some(s) = of {
                    assert(a.tight@[s] is Lent);
                }
            }
        }
    }

    /// The bytes to write next. `None`: there is nothing, or it is still in work.
    pub fn first(&self) -> (r: Option<&[u8]>)
        ensures
            match r {
                Some(b) => self.slots_spec().len() > 0 && self.slots_spec()[0] is Some && b@
                    == self.slots_spec()[0]->0.bytes_spec(),
                None => self.slots_spec().len() == 0 || self.slots_spec()[0] is None,
            },
    {
        if self.slots.is_empty() {
            return None;
        }
        match &self.slots[0] {
            Some(e) => Some(e.bytes.as_slice()),
            None => None,
        }
    }

    /// Nothing is in work, and nothing waits.
    pub fn is_empty(&self) -> (r: bool)
        ensures
            r == (self.slots_spec().len() == 0),
    {
        self.slots.is_empty()
    }

    /// All bytes of [`Self::first`] are written. If that fails, the connection is
    /// closed instead.
    pub fn written(&mut self)
        requires
            old(self).wf(),
            old(self).slots_spec().len() > 0,
            old(self).slots_spec()[0] is Some,
        ensures
            final(self).wf(),
            final(self).in_order(),
            final(self).bounded(),
            final(self).written_spec() == old(self).written_spec() + 1,
            final(self).log_spec() == old(self).log_spec(),
            final(self).slots_spec() == old(self).slots_spec().skip(1),
            forall|slot: int, asked: Item, keeps: Option<int>|
                old(self).awaits(slot, asked, keeps) ==> #[trigger] final(self).awaits(
                    slot,
                    asked,
                    keeps,
                ),
    {
        self.slots.remove(0);
        self.first += 1;
        proof {
            let (a, b) = (old(self), *self);
            assert(b.slots@ =~= a.slots@.skip(1));
            assert(slot_ok(a.slots@[0], a.log@[a.first + 0]));
            lemma_held_bytes(b.slots@);
            assert forall|i: int| 0 <= i < b.slots@.len() implies slot_ok(
                #[trigger] b.slots@[i],
                b.log@[b.first + i],
            ) by {
                assert(slot_ok(a.slots@[i + 1], a.log@[a.first + (i + 1)]));
            }
            assert forall|s: int| 0 <= s < 4 implies home_ok(
                b.log@,
                s,
                #[trigger] b.tight@[s],
                b.lent@[s],
                b.first as int,
            ) by {
                assert(home_ok(a.log@, s, a.tight@[s], a.lent@[s], a.first as int));
            }
            assert forall|k: int, asked: Item, keeps: Option<int>|
                a.awaits(k, asked, keeps) implies #[trigger] b.awaits(k, asked, keeps) by {
                assert(a.slots@[k - a.first] is None);
                if let Some(s) = keeps {
                    assert(a.tight@[s] is Lent);
                }
            }
        }
    }
}

proof fn lemma_held_bytes(slots: Seq<Option<Encoded>>)
    requires
        forall|i: int| 0 <= i < slots.len() ==> ((#[trigger] slots[i]) matches Some(e) ==> e.wf()),
        slots.len() <= MAX_HELD,
    ensures
        held_bytes(slots) <= MAX_HELD * MAX_RECTANGLE,
        held_bytes(slots) <= slots.len() * MAX_RECTANGLE,
    decreases slots.len(),
{
    if slots.len() > 0 {
        let a = slots.drop_last();
        assert(forall|i: int| 0 <= i < a.len() ==> a[i] == slots[i]);
        lemma_held_bytes(a);
        assert(slots.last() matches Some(e) ==> e.wf()) by {
            assert(slots[slots.len() - 1] == slots.last());
        }
        assert(slots.len() * MAX_RECTANGLE == (slots.len() - 1) * MAX_RECTANGLE + MAX_RECTANGLE)
            by (nonlinear_arith);
    }
    assert(slots.len() * MAX_RECTANGLE <= MAX_HELD * MAX_RECTANGLE) by (nonlinear_arith)
        requires
            slots.len() <= MAX_HELD,
    ;
}

} // verus!

/// The trait of the packer, tried with the zlib that stands behind it, and unpacked as
/// a client does, with one reader for each stream.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::zlib::Deflate;
    use miniz_oxide::inflate::stream::{InflateState, inflate};
    use miniz_oxide::{DataFormat, MZFlush};
    use utsushi_fb::encoding::{ENCODING_TIGHT, ENCODING_ZRLE};
    use utsushi_fb::pixel::PixelFormat;
    use utsushi_fb::zrle::MAX_ZRLE;

    /// Bytes that look random.
    fn noise(seed: &mut u32, n: usize) -> Vec<u8> {
        (0..n)
            .map(|_| {
                *seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (*seed >> 16) as u8
            })
            .collect()
    }

    fn header(encoding: i32, width: u16, height: u16) -> Header {
        Header {
            x: 0,
            y: 0,
            width,
            height,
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

    fn reader() -> Box<InflateState> {
        InflateState::new_boxed(DataFormat::Zlib)
    }

    /// Written in the order of the slots, in whatever order they come back, and every
    /// one can be read to its end. Some data is the same as before, so that a packer
    /// that looked back too far would be found out.
    #[test]
    fn zrle_packed_apart_is_one_stream() {
        let mut outbox = Outbox::<Deflate>::new();
        let (mut seed, mut read) = (1, reader());
        let same = noise(&mut seed, 30_000);
        let mut data = vec![same.clone(), same.clone(), vec![7; MAX_ZRLE], same, vec![1]];
        data.extend([12, 1000, MAX_ZRLE, 70_000, 16 * 1024, 1, 0].map(|n| noise(&mut seed, n)));
        // Some at a time, then as many as there is room for.
        let rounds = data.chunks(3).chain(data.chunks(MAX_HELD));
        for (round, some) in rounds.enumerate() {
            let mut done: Vec<_> = some
                .iter()
                .map(|plain| {
                    let ticket = outbox.lend(Need::Zrle, 1).unwrap();
                    ticket.zrle(header(ENCODING_ZRLE, 2048, 64), plain).unwrap()
                })
                .collect();
            assert!(some.len() < MAX_HELD || outbox.lend(Need::Nothing, 1).is_none());
            done.rotate_left(round % some.len());
            for d in done {
                outbox.take_back(d);
            }
            for plain in some {
                let bytes = outbox.first().unwrap();
                assert!(bytes.len() <= MAX_RECTANGLE);
                let n = u32::from_be_bytes(bytes[12..16].try_into().unwrap());
                assert_eq!(n as usize, bytes.len() - 16);
                assert!(unpack(&mut read, &bytes[16..], plain.len()) == *plain);
                outbox.written();
            }
            assert!(outbox.is_empty());
        }
    }

    const FORMAT: PixelFormat = PixelFormat {
        bits_per_pixel: 32,
        depth: 24,
        big_endian: false,
        true_colour: true,
        red_max: 255,
        green_max: 255,
        blue_max: 255,
        red_shift: 16,
        green_shift: 8,
        blue_shift: 0,
    };

    /// The four streams of a client, and what it makes of a rectangle without
    /// filter: the stream, whether it was reset, and the data.
    struct Client([Box<InflateState>; 4]);

    impl Client {
        fn read(&mut self, bytes: &[u8], n: usize) -> (usize, bool, Vec<u8>) {
            let body = &bytes[12..];
            let (control, stream) = (body[0], usize::from(body[0] >> 4 & 3));
            assert!(control < 0x40, "copy");
            for (i, s) in self.0.iter_mut().enumerate() {
                if control >> i & 1 == 1 {
                    *s = reader();
                }
            }
            let reset = control & 15 != 0;
            if n < MIN_PACKED {
                return (stream, reset, body[1..].to_vec());
            }
            let length = 1 + body[1..3].iter().take_while(|&&b| b >= 128).count();
            (
                stream,
                reset,
                unpack(&mut self.0[stream], &body[1 + length..], n),
            )
        }
    }

    /// Every way to use the four streams, mixed: with history, alone, and both on one
    /// stream one after the other.
    #[test]
    fn tight_on_four_streams() {
        let mut client = Client([(); 4].map(|()| reader()));
        let mut outbox = Outbox::<Deflate>::new();
        let format = FORMAT.validate().unwrap();
        let mut seed = 5;
        let on = |stream, alone| Need::Tight { stream, alone };
        // The side of the picture, and whether the client has to be told of a new
        // beginning.
        let steps = [
            (on(0, false), 40, false),
            (on(1, true), 40, false),
            (on(1, true), 30, true),
            (on(0, false), 40, false),
            // Too short for zlib: the stream stays as it is.
            (on(0, false), 1, false),
            (on(2, false), 1, false),
            (on(2, false), 20, false),
            (on(0, false), 40, false),
            (on(0, true), 40, true),
            (on(0, false), 40, true),
            (on(0, false), 40, false),
            (on(1, false), 40, true),
            (on(1, false), 20, false),
            (on(3, true), 1, false),
            (on(3, true), 40, true),
        ];
        let mut room = utsushi_fb::tight::Room::new();
        for three in steps.chunks(3) {
            let mut done = vec![];
            let mut expected = vec![];
            for &(need, side, reset) in three {
                // A stream that goes on waits for its packer.
                let ticket = outbox.lend(need, 1).or_else(|| {
                    let all: Vec<Done<Deflate>> = std::mem::take(&mut done);
                    all.into_iter().for_each(|d| outbox.take_back(d));
                    outbox.lend(need, 1)
                });
                let pixels = noise(&mut seed, side * side * 4);
                let size = FrameSize::new(side as u32, side as u32);
                let frame = FrameRef::new(&pixels, size, side * 4).unwrap();
                let h = header(ENCODING_TIGHT, side as u16, side as u16);
                let ticket = ticket.unwrap();
                done.push(
                    ticket
                        .tight(h, &frame, size.full(), &format, &mut room)
                        .unwrap(),
                );
                let plain: Vec<u8> = pixels.chunks(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
                let Need::Tight { stream, .. } = need else {
                    unreachable!()
                };
                expected.push((usize::from(stream), reset, plain));
            }
            done.into_iter().rev().for_each(|d| outbox.take_back(d));
            for e in expected {
                let bytes = outbox.first().unwrap();
                if e.2.len() < MIN_PACKED {
                    // One pixel is a fill.
                    assert_eq!(bytes[12..], [&[0x80], &e.2[..]].concat());
                } else {
                    assert!(client.read(bytes, e.2.len()) == e);
                }
                outbox.written();
            }
        }
    }

    /// A packer is lent once; what needs none goes on beside it.
    #[test]
    fn one_at_a_time_on_a_stream_with_history() {
        let mut outbox = Outbox::<Deflate>::new();
        let history = Need::Tight {
            stream: 0,
            alone: false,
        };
        let first = outbox.lend(history, 1).unwrap();
        assert!(outbox.lend(history, 1).is_none());
        let second = outbox.lend(Need::Nothing, 1).unwrap();
        outbox.take_back(second.plain(vec![2]).unwrap());
        assert!(outbox.first().is_none(), "the first is still in work");
        outbox.take_back(first.plain(vec![1]).unwrap());
        assert_eq!(outbox.first().unwrap(), [1]);
        outbox.written();
        assert_eq!(outbox.first().unwrap(), [2]);
        assert!(outbox.lend(history, 1).is_some());
    }
}
