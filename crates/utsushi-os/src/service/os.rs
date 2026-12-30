//! The trusted interface of the supervisor thread: processes, jobs, handles,
//! the session list, and the thread's queue of events.
//!
//! [`World`] is ghost: what the calls so far have done, as far as the service
//! can know it. A process counts as exited only once its exit was reported.
//! Other threads of the service may terminate a helper too (the watchdog, a
//! full queue). That is not in the model and needs no rule: a helper may die
//! at any time.

use super::follower::ExitCounted;
use super::notes::*;
use super::status::Accepting;
use utsushi_session::reading::*;
/// For an implementation of [`ServiceOs::create_suspended`].
pub use vstd::prelude::Ghost;
use vstd::prelude::*;

/// Milliseconds since the service started.
pub type Millis = u64;

/// Why the service ends a helper that is still running.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    NoHello,
    Stalled,
    QueueFull,
    Invalid,
    NoSection,
}

/// What the supervisor thread is told.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A session notification: the `WTS_*` code and the session. Windows
    /// promises no order, delivery or timing.
    Session { kind: u32, session: u32 },
    /// Helper `id`'s process has exited. The thread that reads its pipe has ended
    /// before this comes, so nothing that the helper sent is read afterwards. It
    /// has read everything, unless it stopped at a message that was invalid or
    /// found its queue full, or a read failed.
    ///
    /// The one exception: a reader that has not ended 5 s after the exit is not
    /// waited for any longer (another process has a handle to the pipe). It may
    /// then still read. This is logged as an error.
    Exited { id: u64, code: u32 },
    /// The service is ending helper `id`.
    Fault { id: u64, fault: Fault },
    /// The service is stopping.
    Stop,
}

/// What the supervisor tells the log and the other threads of the service.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// Helper `id` runs in `session`. Input for that session and pings go to
    /// it from now on.
    Started { id: u64, session: u32 },
    /// The start in `session` failed, and how that was counted.
    StartFailed {
        session: u32,
        counted: Option<ExitCounted>,
        next_delay: Millis,
    },
    /// Helper `id` has exited: input for its session goes nowhere until the next
    /// one. What has been read of it is as [`Event::Exited`] says.
    Exited { id: u64, session: u32, code: u32 },
    /// How that exit was counted.
    ExitCounted {
        id: u64,
        session: u32,
        counted: Option<ExitCounted>,
        next_delay: Millis,
    },
    /// The last exits in `session` no longer count: it signed out.
    Undone { session: u32, next_delay: Millis },
    /// `session` is signing out: no helper is started in it.
    SigningOut { session: u32 },
    /// The user of `session` signed out and its helper has exited: its entry in
    /// the registry ends.
    SignedOut { session: u32 },
    /// Helper `id` is about to be terminated.
    Terminating { id: u64, session: u32 },
    /// `session` is beyond the limit of [`MAX_HELPERS`]. Once for the session.
    OverLimit { session: u32 },
    /// Reading the session list failed. The list stays as it was.
    ReadingFailed { code: u32 },
    /// The service stops. Every helper is to be sent `Shutdown`.
    Stopping,
    /// Helper `id` has exited after `Shutdown`.
    ExitedAtStop { id: u64, code: u32 },
    /// Helper `id` still runs at the end of the wait after `Shutdown`.
    StillRunning { id: u64 },
}

/// A Windows call failed, with its error code.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OsError {
    pub code: u32,
}

verus! {

/// The longest a reading of the session list is in use (L-8).
pub const SESSION_POLL: Millis = 1_000;

/// The clock never goes beyond this: 146 million years. It leaves room to add
/// the constants without overflow.
pub const MAX_TIME: Millis = 0x3FFF_FFFF_FFFF_FFFF;

/// A process this service created. Its key in [`World::processes`] is the
/// helper's id, which is never used again.
pub struct ProcessModel {
    /// The session of the token it was created with. "The process is run in
    /// the session specified in the token" (CreateProcessAsUserW).
    pub session: u32,
    /// The job it was assigned to.
    pub job: Option<int>,
    /// `ResumeThread` succeeded: it has run.
    pub resumed: bool,
    /// It was told to end, by `TerminateProcess` or the close of its job.
    pub terminated: bool,
    /// Its exit was reported.
    pub exited: bool,
}

/// An open job object, with kill on close.
pub struct JobModel {
    /// The process assigned to it.
    pub process: Option<u64>,
}

pub struct World {
    pub processes: Map<u64, ProcessModel>,
    /// The open jobs.
    pub jobs: Map<int, JobModel>,
    /// The service's open handles that a child could inherit, and whether it
    /// would.
    pub handles: Map<int, bool>,
    /// By helper, the section of notes that it got.
    pub given: Map<u64, int>,
    /// The handles of which Windows once refused to change the inheritance.
    pub stuck: Set<int>,
    /// The clock, as last read.
    pub now: Millis,
    /// The reading of the session list made since the last event or time-out,
    /// if any.
    pub reading: Option<Seq<Listed>>,
    /// When the session list was last read, or reading it last failed.
    pub last_reading: Option<Millis>,
    /// That reading failed.
    pub failed: bool,
    /// What the last reading that did not fail gave.
    pub sessions: Seq<Listed>,
    /// Every reading so far that did not fail, oldest first.
    pub readings: Seq<Seq<Listed>>,
    /// Every event received so far, oldest first.
    pub events: Seq<Event>,
    /// How many calls have failed so far that a start needs: those of
    /// `spawn`, and the reading of the session list.
    pub refused: nat,
    /// Until when the last wait was to last.
    pub waited_until: Millis,
    /// [`Event::Stop`] has arrived, or the service has decided to stop.
    pub stopping: bool,
}

/// The helper cannot run any more: its exit was reported, or it was ended
/// before it ever ran.
pub open spec fn gone(p: ProcessModel) -> bool {
    p.exited || (p.terminated && !p.resumed)
}

// ---- The rules, by property ---------------------------------------------------

/// L-1: the assignment of `id` to `job` is the first to that job, and the
/// first of that process. "All processes within a job must run within the
/// same session as the job" (AssignProcessToJobObject).
pub open spec fn l1_first_assignment(w: World, job: int, id: u64) -> bool {
    &&& w.jobs.dom().contains(job)
    &&& w.jobs[job].process is None
    &&& w.processes.dom().contains(id)
    &&& w.processes[id].job is None
}

/// L-2: a helper is resumed once, only while it is in an open job of its own,
/// and never after it was terminated. A suspended process "does not run until
/// the ResumeThread function is called" (process creation flags).
pub open spec fn l2_may_resume(w: World, id: u64) -> bool {
    &&& w.processes.dom().contains(id)
    &&& !w.processes[id].resumed
    &&& !w.processes[id].terminated
    &&& w.processes[id].job matches Some(j) && w.jobs.dom().contains(j) && w.jobs[j].process
        == Some(id)
}

/// L-3: the handles in the list are open, distinct and inheritable
/// (UpdateProcThreadAttribute). *Added*: no other handle is inheritable.
pub open spec fn l3_handle_list(w: World, list: Seq<int>) -> bool {
    &&& list.no_duplicates()
    &&& forall|i: int|
        0 <= i < list.len() ==> w.handles.dom().contains(#[trigger] list[i]) && w.handles[list[i]]
    &&& forall|h: int| #[trigger]
        w.handles.dom().contains(h) && w.handles[h] ==> list.contains(h)
}

/// L-3: outside a start, no handle of the service is inheritable.
pub open spec fn l3_nothing_inheritable(w: World) -> bool {
    forall|h: int| #[trigger] w.handles.dom().contains(h) ==> !w.handles[h]
}

/// L-4 and L-8: a helper is created only for an interactive session of a
/// reading of the session list that was made after the last event the service
/// received. [`interactive`] excludes session 0 and `0xFFFFFFFF`.
pub open spec fn l4_l8_session_just_read(w: World, session: u32) -> bool {
    w.reading matches Some(list) && interactive(list, session)
}

/// L-5: no helper of `session` that could run exists.
pub open spec fn l5_no_helper_in(w: World, session: u32) -> bool {
    forall|id: u64| #[trigger]
        w.processes.dom().contains(id) && w.processes[id].session == session ==> gone(
            w.processes[id],
        )
}

/// L-6: a job is closed only if its helper is gone, or at stop.
pub open spec fn l6_may_close(w: World, job: int) -> bool {
    &&& w.jobs.dom().contains(job)
    &&& w.stopping || (w.jobs[job].process matches Some(id) ==> w.processes.dom().contains(id)
        && gone(w.processes[id]))
}

/// L-8: a wait starts only while the last reading of the session list is less
/// than 1 s old, and ends before it is older. At stop the list is not
/// followed.
pub open spec fn l8_may_wait(w: World, until: Millis) -> bool {
    w.stopping || (w.last_reading matches Some(t) && w.now < t + SESSION_POLL && until <= t
        + SESSION_POLL)
}

// ---- What the calls do --------------------------------------------------------

/// `w` after an event was received: a reading made before it no longer allows a
/// start.
pub open spec fn received(w: World, event: Option<Event>, until: Millis) -> World {
    World {
        reading: None,
        waited_until: until,
        events: match event {
            Some(e) => w.events.push(e),
            None => w.events,
        },
        stopping: w.stopping || event == Some(Event::Stop),
        processes: match event {
            Some(Event::Exited { id, .. }) => w.processes.insert(
                id,
                ProcessModel { exited: true, ..w.processes[id] },
            ),
            _ => w.processes,
        },
        ..w
    }
}

/// `w` after `job` was closed. "Causes all processes associated with the job
/// to terminate when the last handle to the job is closed"
/// (JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE).
pub open spec fn job_closed(w: World, job: int) -> World {
    World {
        jobs: w.jobs.remove(job),
        processes: match w.jobs[job].process {
            Some(id) => w.processes.insert(
                id,
                ProcessModel { terminated: true, ..w.processes[id] },
            ),
            None => w.processes,
        },
        ..w
    }
}

/// `w` after a call failed that a start needs.
pub open spec fn refusal(w: World) -> World {
    World { refused: w.refused + 1, ..w }
}

/// The new handle `h`, not inheritable.
pub open spec fn handle_created(before: World, after: World, h: int) -> bool {
    &&& !before.handles.dom().contains(h)
    &&& after == (World { handles: before.handles.insert(h, false), ..before })
}

/// The supervisor thread's view of Windows. A value is closed only through
/// the method that takes it.
///
/// Methods that only log, or only tell another thread of the service, may be
/// added without a rule if they ensure that `world()` is unchanged.
pub trait ServiceOs: Sized {
    /// This process's token for one session.
    type Token;

    /// A handle that a child could inherit: a mutex, an event, a pipe end.
    type Handle;

    type Job;

    /// A child process, with its main thread until it is resumed.
    type Process;

    spec fn world(&self) -> World;

    spec fn token_session(token: &Self::Token) -> u32;

    /// The handle itself, not its value: Windows gives the value of a closed
    /// handle to a new one, but two handles never have the same id.
    spec fn handle_id(handle: &Self::Handle) -> int;

    spec fn job_id(job: &Self::Job) -> int;

    /// The helper's id.
    spec fn process_id(process: &Self::Process) -> u64;

    /// The clock never goes back.
    fn now(&mut self) -> (r: Millis)
        ensures
            old(self).world().now <= r <= MAX_TIME,
            final(self).world() == (World { now: r, ..old(self).world() }),
    ;

    /// Waits for the next event, at most until `until`. `None`: nothing came.
    /// Every exit it reports is of a helper it created and not reported yet.
    fn receive(&mut self, until: Millis) -> (r: Option<Event>)
        requires
            l8_may_wait(old(self).world(), until),
        ensures
            final(self).world() == received(old(self).world(), r, until),
            r matches Some(Event::Exited { id, .. }) ==> old(self).world().processes.dom().contains(
                id,
            ) && !old(self).world().processes[id].exited,
    ;

    /// Tells the log and the other threads of the service. Calls nothing that
    /// has a rule.
    fn tell(&mut self, news: News)
        ensures
            final(self).world() == old(self).world(),
    ;

    /// One reading of the session list: `WTSGetActiveConsoleSessionId`, then
    /// `WTSEnumerateSessionsExW`, then `WTSQuerySessionInformationW` for the
    /// protocol of each connected session but the console's. If that query
    /// fails, the session stays in the reading, with `Protocol::NotRead`.
    ///
    /// `Err`: the enumeration failed ("If the function fails, the return value
    /// is zero", WTSEnumerateSessionsExW). Nothing is known then, so it allows
    /// no start, and the list stays as it was.
    ///
    /// L-7: read only once session notifications are accepted, which
    /// `accepting` shows.
    fn read_sessions(&mut self, accepting: &Accepting) -> (r: Result<Reading, OsError>)
        ensures
            match r {
                Ok(reading) => final(self).world() == (World {
                    reading: Some(listed(reading.sessions@)),
                    last_reading: Some(old(self).world().now),
                    failed: false,
                    sessions: listed(reading.sessions@),
                    readings: old(self).world().readings.push(listed(reading.sessions@)),
                    ..old(self).world()
                }),
                Err(_) => final(self).world() == (World {
                    reading: None,
                    last_reading: Some(old(self).world().now),
                    failed: true,
                    refused: old(self).world().refused + 1,
                    ..old(self).world()
                }),
            },
    ;

    /// Hands a reading made at `now` to the registry, with the sessions that
    /// are admitted (`admits` in `supervisor.rs`). Calls nothing that has a rule, and does not wait.
    fn publish(&mut self, reading: Reading, admitted: &Vec<u32>, now: Millis)
        requires
            admitted@.len() <= MAX_HELPERS,
        ensures
            final(self).world() == old(self).world(),
    ;

    /// The service stops by itself: the ids are used up.
    fn stop(&mut self)
        ensures
            final(self).world() == (World { stopping: true, ..old(self).world() }),
    ;

    /// `CreateMutexW`, unnamed, not owned, not inheritable.
    fn create_mutex(&mut self) -> (r: Result<Self::Handle, OsError>)
        ensures
            match r {
                Ok(h) => handle_created(old(self).world(), final(self).world(), Self::handle_id(&h)),
                Err(_) => final(self).world() == refusal(old(self).world()),
            },
    ;

    /// `CreateEventW`, unnamed, auto-reset, not signalled, not inheritable.
    fn create_event(&mut self) -> (r: Result<Self::Handle, OsError>)
        ensures
            match r {
                Ok(h) => handle_created(old(self).world(), final(self).world(), Self::handle_id(&h)),
                Err(_) => final(self).world() == refusal(old(self).world()),
            },
    ;

    /// `CreateFileMappingW` on the paging file, unnamed, not inheritable.
    /// "The initial contents of the pages in a file mapping object backed by the
    /// operating system paging file are 0 (zero)": it names nothing.
    fn create_notes(&mut self) -> (r: Result<Self::Handle, OsError>)
        ensures
            match r {
                Ok(h) => {
                    &&& handle_created(old(self).world(), final(self).world(), Self::handle_id(&h))
                    &&& forall|id: u64| #[trigger]
                        old(self).world().given.dom().contains(id) ==> old(self).world().given[id]
                            != Self::handle_id(&h)
                },
                Err(_) => final(self).world() == refusal(old(self).world()),
            },
    ;

    /// `CreatePipe`; the read end, then the write end, neither inheritable.
    fn create_pipe(&mut self) -> (r: Result<(Self::Handle, Self::Handle), OsError>)
        ensures
            match r {
                Ok((read, write)) => {
                    let (a, b) = (Self::handle_id(&read), Self::handle_id(&write));
                    let before = old(self).world();
                    &&& a != b
                    &&& !before.handles.dom().contains(a) && !before.handles.dom().contains(b)
                    &&& final(self).world() == (World {
                        handles: before.handles.insert(a, false).insert(b, false),
                        ..before
                    })
                },
                Err(_) => final(self).world() == refusal(old(self).world()),
            },
    ;

    /// `SetHandleInformation(HANDLE_FLAG_INHERIT)`. It may fail either way.
    fn set_inheritable(&mut self, handle: &Self::Handle, inheritable: bool) -> (r: Result<
        (),
        OsError,
    >)
        requires
            old(self).world().handles.dom().contains(Self::handle_id(handle)),
        ensures
            match r {
                Ok(()) => final(self).world() == (World {
                    handles: old(self).world().handles.insert(Self::handle_id(handle), inheritable),
                    ..old(self).world()
                }),
                Err(_) => final(self).world() == (World {
                    stuck: old(self).world().stuck.insert(Self::handle_id(handle)),
                    ..refusal(old(self).world())
                }),
            },
    ;

    /// `CloseHandle`.
    fn close(&mut self, handle: Self::Handle)
        requires
            old(self).world().handles.dom().contains(Self::handle_id(&handle)),
        ensures
            final(self).world() == (World {
                handles: old(self).world().handles.remove(Self::handle_id(&handle)),
                ..old(self).world()
            }),
    ;

    /// `OpenProcessToken`, `DuplicateTokenEx`, `SetTokenInformation` with
    /// `TokenSessionId`, `TokenIntegrityLevel` and `TokenUIAccess` (ADR-021).
    fn session_token(&mut self, session: u32) -> (r: Result<Self::Token, OsError>)
        ensures
            match r {
                Ok(t) => final(self).world() == old(self).world() && Self::token_session(&t)
                    == session,
                Err(_) => final(self).world() == refusal(old(self).world()),
            },
    ;

    /// `CreateJobObjectW` and `SetInformationJobObject` with
    /// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
    fn create_job(&mut self) -> (r: Result<Self::Job, OsError>)
        ensures
            match r {
                Ok(job) => {
                    &&& !old(self).world().jobs.dom().contains(Self::job_id(&job))
                    &&& final(self).world() == (World {
                        jobs: old(self).world().jobs.insert(
                            Self::job_id(&job),
                            JobModel { process: None },
                        ),
                        ..old(self).world()
                    })
                },
                Err(_) => final(self).world() == refusal(old(self).world()),
            },
    ;

    /// `CreateProcessAsUserW` with `CREATE_SUSPENDED`: helper `id`, on
    /// `winsta0\default`, which inherits these handles and no other
    /// (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`): the mutex, the event, the pipe
    /// ends it reads and writes, and the notes of its slot.
    #[allow(clippy::too_many_arguments)]
    fn create_suspended(
        &mut self,
        id: u64,
        token: &Self::Token,
        mutex: &Self::Handle,
        event: &Self::Handle,
        reads: &Self::Handle,
        writes: &Self::Handle,
        notes: &Self::Handle,
        slot: Ghost<SlotNotes>,
    ) -> (r: Result<Self::Process, OsError>)
        requires
            !old(self).world().processes.dom().contains(id),
            l3_handle_list(
                old(self).world(),
                seq![
                    Self::handle_id(mutex),
                    Self::handle_id(event),
                    Self::handle_id(reads),
                    Self::handle_id(writes),
                    Self::handle_id(notes),
                ],
            ),
            l4_l8_session_just_read(old(self).world(), Self::token_session(token)),
            // So the last helper no longer writes into the notes either.
            l5_no_helper_in(old(self).world(), Self::token_session(token)),
            slot@.handle == Self::handle_id(notes),
            slot@.first <= id,
            z1_same_notes(
                old(self).world(),
                old(self).world().given,
                Self::token_session(token),
                slot@,
            ),
            !old(self).world().stopping,
        ensures
            match r {
                Ok(p) => {
                    &&& Self::process_id(&p) == id
                    &&& final(self).world() == (World {
                        processes: old(self).world().processes.insert(
                            id,
                            ProcessModel {
                                session: Self::token_session(token),
                                job: None,
                                resumed: false,
                                terminated: false,
                                exited: false,
                            },
                        ),
                        given: old(self).world().given.insert(id, Self::handle_id(notes)),
                        ..old(self).world()
                    })
                },
                Err(_) => final(self).world() == refusal(old(self).world()),
            },
    ;

    /// `AssignProcessToJobObject`.
    fn assign(&mut self, job: &Self::Job, process: &Self::Process) -> (r: Result<(), OsError>)
        requires
            l1_first_assignment(
                old(self).world(),
                Self::job_id(job),
                Self::process_id(process),
            ),
        ensures
            match r {
                Ok(()) => {
                    let (w, j, id) = (
                        old(self).world(),
                        Self::job_id(job),
                        Self::process_id(process),
                    );
                    final(self).world() == (World {
                        jobs: w.jobs.insert(j, JobModel { process: Some(id) }),
                        processes: w.processes.insert(
                            id,
                            ProcessModel { job: Some(j), ..w.processes[id] },
                        ),
                        ..w
                    })
                },
                Err(_) => final(self).world() == refusal(old(self).world()),
            },
    ;

    /// Starts the threads that read, write and wait for helper `id`, with the
    /// service's ends of its handles. Its exit is reported from then on.
    /// Before it is resumed: if this fails, the helper has not run.
    fn connect(
        &mut self,
        process: &Self::Process,
        mutex: Self::Handle,
        event: Self::Handle,
        to_helper: Self::Handle,
        from_helper: Self::Handle,
    ) -> (r: Result<(), OsError>)
        requires
            old(self).world().processes.dom().contains(Self::process_id(process)),
            !old(self).world().processes[Self::process_id(process)].resumed,
        ensures
            final(self).world() == if r is Ok {
                old(self).world()
            } else {
                refusal(old(self).world())
            },
    ;

    /// `ResumeThread`. "If the function fails, the return value is (DWORD) -1."
    fn resume(&mut self, process: &Self::Process) -> (r: Result<(), OsError>)
        requires
            l2_may_resume(old(self).world(), Self::process_id(process)),
        ensures
            match r {
                Ok(()) => {
                    let (w, id) = (old(self).world(), Self::process_id(process));
                    final(self).world() == (World {
                        processes: w.processes.insert(
                            id,
                            ProcessModel { resumed: true, ..w.processes[id] },
                        ),
                        ..w
                    })
                },
                Err(_) => final(self).world() == refusal(old(self).world()),
            },
    ;

    /// `TerminateProcess`: "initiates termination and returns immediately". A
    /// failure means that the process has ended.
    fn terminate(&mut self, process: &Self::Process)
        requires
            old(self).world().processes.dom().contains(Self::process_id(process)),
        ensures
            ({
                let (w, id) = (old(self).world(), Self::process_id(process));
                final(self).world() == (World {
                    processes: w.processes.insert(
                        id,
                        ProcessModel { terminated: true, ..w.processes[id] },
                    ),
                    ..w
                })
            }),
    ;

    /// Closes the job, which ends its helper if that still runs.
    fn close_job(&mut self, job: Self::Job)
        requires
            l6_may_close(old(self).world(), Self::job_id(&job)),
        ensures
            final(self).world() == job_closed(old(self).world(), Self::job_id(&job)),
    ;
}

} // verus!
