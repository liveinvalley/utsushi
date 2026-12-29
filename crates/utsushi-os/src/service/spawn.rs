//! Starting one helper: L-1 to L-6 on every path.

use super::notes::*;
use super::os::*;
use vstd::prelude::*;

/// A helper that runs, with its own job.
#[verus_verify]
pub struct Helper<O: ServiceOs> {
    pub process: O::Process,
    pub job: O::Job,
}

verus! {

/// `w` with helper `id` running in `session`, in the new job `job`.
pub open spec fn helper_added(before: World, after: World, id: u64, session: u32, job: int) -> bool {
    &&& !before.jobs.dom().contains(job)
    &&& after.jobs == before.jobs.insert(job, JobModel { process: Some(id) })
    &&& after.processes == before.processes.insert(
        id,
        ProcessModel {
            session,
            job: Some(job),
            resumed: true,
            terminated: false,
            exited: false,
        },
    )
}

/// A failed start leaves no job, and no process but one that was terminated
/// and never resumed (L-2).
pub open spec fn start_undone(before: World, after: World, id: u64) -> bool {
    &&& after.jobs == before.jobs
    &&& after.processes == before.processes || {
        &&& after.processes == before.processes.insert(id, after.processes[id])
        &&& after.processes[id].terminated
        &&& !after.processes[id].resumed
    }
}

/// If helper `id` was created, in `session`, it got the notes `h`.
pub open spec fn notes_given(before: World, after: World, id: u64, session: u32, h: int) -> bool {
    ||| after.processes.dom() == before.processes.dom() && after.given == before.given
    ||| {
        &&& after.processes.dom() == before.processes.dom().insert(id)
        &&& after.processes[id].session == session
        &&& after.given == before.given.insert(id, h)
    }
}

} // verus!

/// Starts helper `id` in `session`: create suspended, clear the inheritance,
/// assign to a new job, start the helper's threads, resume. A step that fails
/// undoes the ones before.
///
/// The rules L-1 to L-6 and Z-1 are the `requires` of the calls it makes; that
/// they hold at each call is what the proof of this function shows.
///
/// The notes of the slot come back, also after a start that failed. Only if they
/// stay inheritable, because Windows refused to change that, they are closed: L-3
/// comes first. The start has failed then.
#[verus_spec(r =>
    requires
        !old(os).world().processes.dom().contains(id),
        !old(os).world().stopping,
        l3_nothing_inheritable(old(os).world()),
        l4_l8_session_just_read(old(os).world(), session),
        l5_no_helper_in(old(os).world(), session),
        old(os).world().handles.dom().contains(O::handle_id(&notes)),
        slot@.handle == O::handle_id(&notes),
        slot@.first <= id,
        z1_same_notes(old(os).world(), old(os).world().given, session, slot@),
    ensures
        // L-3, on every path.
        l3_nothing_inheritable(final(os).world()),
        match r.1 {
            // L-4: in the session asked for.
            Ok(helper) => {
                &&& O::process_id(&helper.process) == id
                &&& helper_added(
                    old(os).world(),
                    final(os).world(),
                    id,
                    session,
                    O::job_id(&helper.job),
                )
                &&& r.0 is Some
            },
            // L-2, L-5: nothing runs.
            Err(_) => {
                &&& start_undone(old(os).world(), final(os).world(), id)
                &&& l5_no_helper_in(final(os).world(), session)
                // Not without a call that failed.
                &&& old(os).world().refused < final(os).world().refused
            },
        },
        // Z-1: the notes that the helper got, if there is one.
        notes_given(old(os).world(), final(os).world(), id, session, slot@.handle),
        r.0 matches Some(h) ==> O::handle_id(&h) == slot@.handle && final(os).world().handles.dom().contains(slot@.handle),
        // They are lost only if Windows refused to change their inheritance.
        r.0 is None ==> final(os).world().stuck.contains(slot@.handle),
        old(os).world().stuck.subset_of(final(os).world().stuck),
        // The notes of the other slots stay open.
        forall|h: int| #[trigger] old(os).world().handles.dom().contains(h) && h != slot@.handle ==> final(os).world().handles.dom().contains(h),
        // Nothing else changes but the handles.
        final(os).world() == (World {
            processes: final(os).world().processes,
            jobs: final(os).world().jobs,
            handles: final(os).world().handles,
            given: final(os).world().given,
            stuck: final(os).world().stuck,
            refused: final(os).world().refused,
            ..old(os).world()
        }),
        old(os).world().refused <= final(os).world().refused,
)]
pub fn spawn<O: ServiceOs>(
    os: &mut O,
    id: u64,
    session: u32,
    notes: O::Handle,
    slot: Ghost<SlotNotes>,
) -> (Option<O::Handle>, Result<Helper<O>, OsError>) {
    let token = match os.session_token(session) {
        Ok(t) => t,
        Err(e) => return (Some(notes), Err(e)),
    };
    let mutex = match os.create_mutex() {
        Ok(h) => h,
        Err(e) => return (Some(notes), Err(e)),
    };
    let event = match os.create_event() {
        Ok(h) => h,
        Err(e) => {
            os.close(mutex);
            return (Some(notes), Err(e));
        }
    };
    let (reads, to_helper) = match os.create_pipe() {
        Ok(h) => h,
        Err(e) => {
            os.close(mutex);
            os.close(event);
            return (Some(notes), Err(e));
        }
    };
    let (from_helper, writes) = match os.create_pipe() {
        Ok(h) => h,
        Err(e) => {
            os.close(mutex);
            os.close(event);
            os.close(reads);
            os.close(to_helper);
            return (Some(notes), Err(e));
        }
    };
    let mut failed = None;
    if let Err(e) = os.set_inheritable(&mutex, true) {
        failed = Some(e);
    } else if let Err(e) = os.set_inheritable(&event, true) {
        failed = Some(e);
    } else if let Err(e) = os.set_inheritable(&reads, true) {
        failed = Some(e);
    } else if let Err(e) = os.set_inheritable(&writes, true) {
        failed = Some(e);
    } else if let Err(e) = os.set_inheritable(&notes, true) {
        failed = Some(e);
    }
    if let Some(e) = failed {
        os.close(mutex);
        os.close(event);
        os.close(reads);
        os.close(writes);
        os.close(to_helper);
        os.close(from_helper);
        return (Some(notes), Err(e));
    }
    proof! {
        let l = seq![O::handle_id(&mutex), O::handle_id(&event), O::handle_id(&reads), O::handle_id(&writes), O::handle_id(&notes)];
        assert(l[0] == O::handle_id(&mutex) && l[1] == O::handle_id(&event) && l[2] == O::handle_id(&reads) && l[3] == O::handle_id(&writes) && l[4] == O::handle_id(&notes));
        assert(l3_handle_list(os.world(), l));
    }
    let created = os.create_suspended(id, &token, &mutex, &event, &reads, &writes, &notes, slot);
    let mut failed = None;
    let notes = match os.set_inheritable(&notes, false) {
        Ok(()) => Some(notes),
        Err(e) => {
            os.close(notes);
            failed = Some(e);
            None
        }
    };
    os.close(reads);
    os.close(writes);
    let process = match created {
        Ok(p) => p,
        Err(e) => {
            os.close(mutex);
            os.close(event);
            os.close(to_helper);
            os.close(from_helper);
            return (notes, Err(e));
        }
    };
    if failed.is_some() {
    } else if let Err(e) = os.set_inheritable(&mutex, false) {
        failed = Some(e);
    } else if let Err(e) = os.set_inheritable(&event, false) {
        failed = Some(e);
    }
    if let Some(e) = failed {
        os.terminate(&process);
        os.close(mutex);
        os.close(event);
        os.close(to_helper);
        os.close(from_helper);
        proof! { assert(os.world().processes =~= old(os).world().processes.insert(id, os.world().processes[id])); }
        return (notes, Err(e));
    }
    let job = match os.create_job() {
        Ok(j) => j,
        Err(e) => {
            os.terminate(&process);
            proof! { assert(os.world().processes =~= old(os).world().processes.insert(id, os.world().processes[id])); }
            return (notes, Err(e));
        }
    };
    if let Err(e) = os.assign(&job, &process) {
        os.terminate(&process);
        os.close_job(job);
        proof! { assert(os.world().jobs =~= old(os).world().jobs); assert(os.world().processes =~= old(os).world().processes.insert(id, os.world().processes[id])); }
        return (notes, Err(e));
    }
    let mut r = os.connect(&process, mutex, event, to_helper, from_helper);
    if r.is_ok() {
        r = os.resume(&process);
    }
    if let Err(e) = r {
        os.terminate(&process);
        os.close_job(job);
        proof! {
            assert(os.world().jobs =~= old(os).world().jobs);
            assert(os.world().processes =~= old(os).world().processes.insert(id, os.world().processes[id]));
        }
        return (notes, Err(e));
    }
    proof! {
        assert(os.world().processes =~= old(os).world().processes.insert(id, ProcessModel { session, job: Some(O::job_id(&job)), resumed: true, terminated: false, exited: false }));
        assert(os.world().jobs =~= old(os).world().jobs.insert(O::job_id(&job), JobModel { process: Some(id) }));
    }
    (notes, Ok(Helper { process, job }))
}
