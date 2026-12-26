//! L-9: passing a section to the helper. L-10: collecting from it.

use super::os::OsError;
#[allow(unused_imports)]
use utsushi_ipc::layout::*;
use utsushi_ipc::memory::SectionMemory;
#[allow(unused_imports)]
use utsushi_ipc::reader::*;
use utsushi_ipc::reader::{Collection, SectionReader};
#[allow(unused_imports)]
use utsushi_ipc::sync::*;
use vstd::prelude::*;

verus! {

/// The handles of one helper's process that this service made there, and the
/// slot of the queue to that helper. One value for each helper, so that a
/// handle of one is never closed in another.
pub trait RemoteHandles {
    /// The handle values the service made in the helper and knows that the
    /// writer thread never had. Once the writer has taken a value, the helper
    /// may close it and Windows may give the value to another handle.
    spec fn unsent(&self) -> Set<u64>;

    /// How many sections were duplicated into the helper.
    spec fn made(&self) -> nat;

    /// The value in the slot, unless the writer thread has taken it meanwhile.
    spec fn slot(&self) -> Option<u64>;

    /// `DuplicateHandle` of the newest section into the helper.
    fn duplicate(&mut self) -> (r: Result<u64, OsError>)
        ensures
            final(self).slot() == old(self).slot(),
            match r {
                Ok(v) => final(self).unsent() == old(self).unsent().insert(v) && final(self).made()
                    == old(self).made() + 1,
                Err(_) => final(self).unsent() == old(self).unsent() && final(self).made() == old(
                    self,
                ).made(),
            },
    ;

    /// Puts the `Section` message with `value` into the slot, ahead of the
    /// queue. Returns the value the writer thread will never have: the one it
    /// replaced, or this one if the helper has ended.
    fn offer(&mut self, value: u64) -> (r: Option<u64>)
        requires
            old(self).unsent().contains(value),
        ensures
            r matches Some(v) ==> v == value || Some(v) == old(self).slot(),
            final(self).unsent() == match r {
                Some(v) => old(self).unsent().remove(value).insert(v),
                None => old(self).unsent().remove(value),
            },
            final(self).slot() == if r == Some(value) {
                None
            } else {
                Some(value)
            },
            final(self).made() == old(self).made(),
    ;

    /// `DuplicateHandle` with `DUPLICATE_CLOSE_SOURCE`, which closes the
    /// handle in the helper "regardless of any error status returned". L-9:
    /// only a value that the writer never had.
    fn close_remote(&mut self, value: u64)
        requires
            old(self).unsent().contains(value),
        ensures
            final(self).unsent() == old(self).unsent().remove(value),
            final(self).slot() == old(self).slot(),
            final(self).made() == old(self).made(),
    ;
}

} // verus!

/// Gives the helper the newest section; `false` if the helper has ended.
/// *Added*: no handle stays open in the helper that the helper does not know
/// of.
#[verus_spec(r =>
    requires
        old(remote).unsent() == Set::<u64>::empty(),
    ensures
        final(remote).unsent() == Set::<u64>::empty(),
        r matches Ok(handed) ==> {
            &&& final(remote).made() == old(remote).made() + 1
            &&& handed <==> final(remote).slot() is Some
        },
)]
pub fn pass_section<R: RemoteHandles>(remote: &mut R) -> Result<bool, OsError> {
    let v = match remote.duplicate() {
        Ok(v) => v,
        Err(e) => return Err(e),
    };
    let back = remote.offer(v);
    let mut handed = true;
    if let Some(w) = back {
        if w == v {
            handed = false;
        }
        remote.close_remote(w);
    }
    proof! { assert(remote.unsent() =~= Set::<u64>::empty()); }
    Ok(handed)
}

/// How a wait for the section's mutex ended.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// `WAIT_OBJECT_0`.
    Owned,
    /// `WAIT_ABANDONED`: owned too, but the helper died holding it, and the
    /// protected data "is in an undefined state" (mutex objects).
    Abandoned,
    Failed,
}

verus! {

/// A call on the mutex, and how many calls on the memory it guards came
/// before.
pub enum LockCall {
    Wait { result: Wait, at: nat },
    Release { at: nat },
}

/// The mutex that guards a section. The calls name the memory it guards, so
/// that the record shows which accesses were made while it was owned.
pub trait SectionMutex {
    spec fn calls(&self) -> Seq<LockCall>;

    /// This thread owns the mutex.
    spec fn owned(&self) -> bool;

    /// `WaitForSingleObject`, without a time-out.
    fn wait<M: SectionMemory>(&mut self, guarded: &M) -> (r: Wait)
        requires
            !old(self).owned(),
        ensures
            final(self).owned() == !(r is Failed),
            final(self).calls() == old(self).calls().push(
                LockCall::Wait { result: r, at: guarded.log().len() },
            ),
    ;

    /// `ReleaseMutex`, once for each wait that gave the ownership.
    fn release<M: SectionMemory>(&mut self, guarded: &M)
        requires
            old(self).owned(),
        ensures
            !final(self).owned(),
            final(self).calls() == old(self).calls().push(
                LockCall::Release { at: guarded.log().len() },
            ),
    ;
}

} // verus!

/// Why nothing was collected.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotCollected {
    /// The thread of the helper that owned the mutex has ended.
    Abandoned,
    /// The wait failed. It says nothing about the helper, which may live.
    WaitFailed,
}

/// One collection under the mutex. `Err`: nothing was read, and the frame is as
/// before (L-10).
#[verus_spec(r =>
    requires
        old(reader).wf(),
        !old(mutex).owned(),
        old(section).len_spec() == section_size_of(old(reader).layout_spec().size_spec()),
    ensures
        final(reader).wf(),
        final(reader).layout_spec() == old(reader).layout_spec(),
        !final(mutex).owned(),
        ({
            let before = old(section).log();
            let after = final(section).log();
            let calls = old(mutex).calls();
            match r {
                // Every access lies between the wait and the release.
                Ok(_) => final(mutex).calls() == calls.push(
                    LockCall::Wait { result: Wait::Owned, at: before.len() },
                ).push(LockCall::Release { at: after.len() }),
                Err(why) => {
                    &&& after == before
                    &&& final(reader).frame_view() == old(reader).frame_view()
                    &&& final(mutex).calls() == match why {
                        NotCollected::Abandoned => calls.push(
                            LockCall::Wait { result: Wait::Abandoned, at: before.len() },
                        ).push(LockCall::Release { at: before.len() }),
                        NotCollected::WaitFailed => calls.push(
                            LockCall::Wait { result: Wait::Failed, at: before.len() },
                        ),
                    }
                },
            }
        }),
        // *Added*: `Ok` is a whole collection (I-4, step 3).
        r is Ok && old(section).exact() && in_sync(
            old(reader).layout_spec().size_spec(),
            old(reader).frame_view(),
            old(section).view(),
        ) ==> frame_equals_section(
            old(reader).layout_spec().size_spec(),
            final(reader).frame_view(),
            final(section).view(),
        ),
)]
pub fn collect_locked<L: SectionMutex, M: SectionMemory>(
    mutex: &mut L,
    section: &mut M,
    reader: &mut SectionReader,
) -> Result<Collection, NotCollected> {
    match mutex.wait(section) {
        Wait::Owned => {
            let c = reader.collect(section);
            mutex.release(section);
            Ok(c)
        }
        Wait::Abandoned => {
            mutex.release(section);
            Err(NotCollected::Abandoned)
        }
        Wait::Failed => Err(NotCollected::WaitFailed),
    }
}
