//! What a client reads of the zlib data of a connection, rectangle by rectangle
//! (U-4, P5 instruction §4.1). Definitions and lemmas only.
//!
//! The [`Log`] has one [`Item`] for every rectangle of the connection, in the order
//! in which they are written. [`valid`] says that each one fits what the client has
//! read before it. An item may still be awaited, as several are encoded at once:
//! what comes for it changes nothing about those after it ([`lemma_answered`]).

use vstd::prelude::*;

/// The zlib streams that a client keeps.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Zrle,
    /// One of four, 0 to 3.
    Tight(u8),
}

verus! {

/// How data joins the stream that the client reads.
#[allow(dead_code)]
pub enum How {
    /// With a zlib header, from a new packer. `reset`: the rectangle tells the
    /// client to begin the stream anew. Without it, the stream must not have begun.
    Begins { reset: bool },
    /// It goes on where its packer has stopped.
    Follows,
    /// From a packer that began apart ([`crate::packing::Pack::apart`]).
    Apart,
}

/// The zlib data of one rectangle: all that its packer gave for it, flushed.
#[allow(dead_code)]
pub struct Chunk {
    pub which: Which,
    pub how: How,
    /// What the packer had given before, since it began.
    pub before: Seq<u8>,
    pub bytes: Seq<u8>,
}

/// One rectangle.
#[allow(dead_code)]
pub enum Item {
    /// It takes nothing from a stream.
    Nothing,
    /// It is in work. ZRLE always has data; Tight may turn out to have none.
    Awaited { which: Which, how: How, before: Seq<u8> },
    Data(Chunk),
}

pub type Log = Seq<Item>;

/// A stream as the client has it after some rectangles.
#[allow(dead_code)]
pub enum Run {
    /// Nothing has come.
    New,
    /// All that one packer has given since it began, and nothing else. Only that
    /// packer can go on.
    Open(Seq<u8>),
    /// Something has come, and no packer can go on.
    Apart,
    /// Nobody knows yet whether something will have come.
    Unknown,
}

/// The client can read such data after `run`.
pub open spec fn fits(run: Run, which: Which, how: How, before: Seq<u8>) -> bool {
    match how {
        How::Begins { reset } => before == Seq::<u8>::empty() && (run is New || reset
            && which is Tight),
        How::Follows => run == Run::Open(before),
        How::Apart => run is Open || run is Apart,
    }
}

pub open spec fn about(item: Item, w: Which) -> bool {
    match item {
        Item::Nothing => false,
        Item::Awaited { which, .. } => which == w,
        Item::Data(c) => c.which == w,
    }
}

pub open spec fn step(run: Run, item: Item, w: Which) -> Run {
    match item {
        Item::Nothing => run,
        Item::Awaited { which, .. } => if which != w {
            run
        } else if w is Zrle {
            Run::Apart
        } else {
            Run::Unknown
        },
        Item::Data(c) => if c.which != w {
            run
        } else {
            match c.how {
                How::Begins { .. } => Run::Open(c.bytes),
                How::Follows => Run::Open(c.before + c.bytes),
                How::Apart => Run::Apart,
            }
        },
    }
}

/// Stream `w` after all of `log`.
pub open spec fn run_of(log: Log, w: Which) -> Run
    decreases log.len(),
{
    if log.len() == 0 {
        Run::New
    } else {
        step(run_of(log.drop_last(), w), log.last(), w)
    }
}

pub open spec fn item_fits(log: Log, item: Item) -> bool {
    match item {
        Item::Nothing => true,
        Item::Awaited { which, how, before } => fits(run_of(log, which), which, how, before),
        Item::Data(c) => fits(run_of(log, c.which), c.which, c.how, c.before),
    }
}

/// U-4: every rectangle fits what the client has read before it. So for each
/// stream it gets all that a packer has given, from its beginning, in order and
/// without a gap, and after it only parts that stand by themselves, or a new
/// beginning that it was told of.
pub open spec fn valid(log: Log) -> bool
    decreases log.len(),
{
    log.len() > 0 ==> valid(log.drop_last()) && item_fits(log.drop_last(), log.last())
}

/// `new` is what was awaited as `item`.
pub open spec fn answers(item: Item, new: Item) -> bool {
    match (item, new) {
        (Item::Nothing, Item::Nothing) => true,
        (Item::Awaited { which, how, before }, Item::Data(c)) => c.which == which && c.how == how
            && c.before == before,
        (Item::Awaited { which, .. }, Item::Nothing) => which is Tight,
        _ => false,
    }
}

/// What may follow `a` may follow `b`.
pub open spec fn allows_less(a: Run, b: Run) -> bool {
    a == b || a is Unknown || a is Apart && b is Open
}

pub proof fn lemma_push(log: Log, item: Item)
    ensures
        forall|w: Which| #[trigger]
            run_of(log.push(item), w) == step(run_of(log, w), item, w),
        valid(log.push(item)) <==> valid(log) && item_fits(log, item),
{
    assert(log.push(item).drop_last() =~= log);
}

proof fn lemma_step(log: Log, item: Item, w: Which, b: Run)
    requires
        item_fits(log, item),
        allows_less(run_of(log, w), b),
    ensures
        allows_less(step(run_of(log, w), item, w), step(b, item, w)),
{
}

/// What comes for an awaited rectangle keeps the log valid, and every stream at
/// least as open as it was.
pub proof fn lemma_answered(log: Log, k: int, new: Item)
    requires
        valid(log),
        0 <= k < log.len(),
        answers(log[k], new),
    ensures
        valid(log.update(k, new)),
        forall|w: Which|
            allows_less(#[trigger] run_of(log, w), run_of(log.update(k, new), w)),
    decreases log.len(),
{
    let (a, b) = (log.drop_last(), log.update(k, new).drop_last());
    if k == log.len() - 1 {
        assert(b =~= a);
    } else {
        lemma_answered(a, k, new);
        assert(b =~= a.update(k, new));
        let last = log.last();
        assert(log.update(k, new).last() == last);
        assert forall|w: Which| allows_less(
            #[trigger] run_of(log, w),
            run_of(log.update(k, new), w),
        ) by {
            lemma_step(a, last, w, run_of(b, w));
        }
    }
}

/// An item of a valid log fits what is before it.
pub proof fn lemma_item(log: Log, k: int)
    requires
        valid(log),
        0 <= k < log.len(),
    ensures
        item_fits(log.take(k), log[k]),
    decreases log.len(),
{
    if k == log.len() - 1 {
        assert(log.take(k) =~= log.drop_last());
    } else {
        lemma_item(log.drop_last(), k);
        assert(log.drop_last().take(k) =~= log.take(k));
    }
}

/// If nothing after item `k` is about `w`, the stream is as item `k` left it.
pub proof fn lemma_last(log: Log, k: int, w: Which)
    requires
        0 <= k < log.len(),
        forall|j: int| k < j < log.len() ==> !about(#[trigger] log[j], w),
    ensures
        run_of(log, w) == step(run_of(log.take(k), w), log[k], w),
    decreases log.len(),
{
    if k == log.len() - 1 {
        assert(log.take(k) =~= log.drop_last());
    } else {
        lemma_last(log.drop_last(), k, w);
        assert(log.drop_last().take(k) =~= log.take(k));
        assert(!about(log[log.len() - 1], w));
    }
}

} // verus!
