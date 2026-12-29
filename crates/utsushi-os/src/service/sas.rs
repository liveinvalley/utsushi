//! T-1, and L-3 for its start: Ctrl+Alt+Del (ADR-016, way B; P4 instruction
//! §3.4). Runs on the supervisor thread, like every start of a process.

// The bodies come with the proofs.
#![allow(unused_variables, dead_code)]

use super::os::*;
use utsushi_session::reading::*;
use vstd::prelude::*;

verus! {

/// The process is ended if it still runs after this time.
pub const SAS_LIMIT: Millis = 5_000;

/// The process in one session.
pub struct SasProcess {
    /// When it was started.
    pub started: Millis,
    /// It is in a job of its own, with kill on close.
    pub confined: bool,
    pub resumed: bool,
    /// Its end was requested.
    pub ending: bool,
}

/// By session, the processes whose exit was not reported yet.
pub type SasProcesses = Map<u32, SasProcess>;

/// `session` is an interactive one of the reading.
pub open spec fn in_reading(r: Reading, session: u32) -> bool {
    interactive(listed(r.sessions@), session)
}

/// Somebody is signed in to it.
pub open spec fn signed_in(r: Reading, session: u32) -> bool {
    exists|i: int| #[trigger]
        first_of_id(listed(r.sessions@), i) && r.sessions@[i].id == session
            && r.sessions@[i].user is Some
}

/// T-1: the process may be created.
pub open spec fn t1_may_start(r: Reading, p: SasProcesses, session: u32) -> bool {
    in_reading(r, session) && signed_in(r, session) && !p.dom().contains(session)
}

/// T-1: `SendSAS(FALSE)` may be called: it reaches the console and nothing else.
pub open spec fn t1_may_call(r: Reading, session: u32) -> bool {
    r.console == Some(session) && in_reading(r, session) && !signed_in(r, session)
}

/// What Ctrl+Alt+Del needs beyond [`ServiceOs`]. No method here changes
/// `world()` but by a handle that is made and closed within the call.
pub trait SasOs: ServiceOs {
    /// The token of a session's user, with the UIAccess flag set.
    type UserToken;

    spec fn sas(&self) -> SasProcesses;

    spec fn user_token_session(token: &Self::UserToken) -> u32;

    /// `WTSQueryUserToken`, `DuplicateTokenEx`, and `SetTokenInformation` with
    /// `TokenUIAccess` and with the integrity level (ADR-016, protection 2).
    fn user_token(&mut self, session: u32) -> (r: Result<Self::UserToken, OsError>)
        ensures
            final(self).world() == old(self).world(),
            final(self).sas() == old(self).sas(),
            r matches Ok(t) ==> Self::user_token_session(&t) == session,
    ;

    /// `CreateProcessAsUserW`, suspended, with no handle to inherit, without a
    /// console, with the descriptor for process and thread, the start policy
    /// against extension points and the error mode (ADR-016, protections 1 to
    /// 4). L-3: nothing is inheritable at this moment.
    fn create_sas(&mut self, token: &Self::UserToken, reading: &Reading) -> (r: Result<(), OsError>)
        requires
            t1_may_start(*reading, old(self).sas(), Self::user_token_session(token)),
            l3_nothing_inheritable(old(self).world()),
            !old(self).world().stopping,
        ensures
            final(self).world() == old(self).world(),
            final(self).sas() == match r {
                Ok(()) => old(self).sas().insert(
                    Self::user_token_session(token),
                    SasProcess {
                        started: old(self).world().now,
                        confined: false,
                        resumed: false,
                        ending: false,
                    },
                ),
                Err(_) => old(self).sas(),
            },
    ;

    /// A job of its own, then `AssignProcessToJobObject`, as L-1 has it.
    fn confine_sas(&mut self, session: u32) -> (r: Result<(), OsError>)
        requires
            old(self).sas().dom().contains(session),
            !old(self).sas()[session].confined,
            !old(self).sas()[session].resumed,
        ensures
            final(self).world() == old(self).world(),
            final(self).sas() == match r {
                Ok(()) => old(self).sas().insert(
                    session,
                    SasProcess { confined: true, ..old(self).sas()[session] },
                ),
                Err(_) => old(self).sas(),
            },
    ;

    /// `ResumeThread`, as L-2 has it. Its exit is reported from now on.
    fn resume_sas(&mut self, session: u32) -> (r: Result<(), OsError>)
        requires
            old(self).sas().dom().contains(session),
            old(self).sas()[session].confined,
            !old(self).sas()[session].resumed,
            !old(self).sas()[session].ending,
        ensures
            final(self).world() == old(self).world(),
            final(self).sas() == match r {
                Ok(()) => old(self).sas().insert(
                    session,
                    SasProcess { resumed: true, ..old(self).sas()[session] },
                ),
                Err(_) => old(self).sas(),
            },
    ;

    /// `TerminateProcess`. One that never ran is gone with it.
    fn end_sas(&mut self, session: u32)
        requires
            old(self).sas().dom().contains(session),
        ensures
            final(self).world() == old(self).world(),
            final(self).sas() == if old(self).sas()[session].resumed {
                old(self).sas().insert(
                    session,
                    SasProcess { ending: true, ..old(self).sas()[session] },
                )
            } else {
                old(self).sas().remove(session)
            },
    ;

    /// Its exit was reported.
    fn reap_sas(&mut self, session: u32)
        requires
            old(self).sas().dom().contains(session),
        ensures
            final(self).world() == old(self).world(),
            final(self).sas() == old(self).sas().remove(session),
    ;

    /// `SendSAS(FALSE)`, by the service. It reports no error.
    fn send_sas_to_console(&mut self, session: u32, reading: &Reading)
        requires
            t1_may_call(*reading, session),
        ensures
            final(self).world() == old(self).world(),
            final(self).sas() == old(self).sas(),
    ;
}

/// Between two steps of the supervisor.
pub open spec fn sas_ok(p: SasProcesses) -> bool {
    forall|s: u32| #[trigger] p.dom().contains(s) ==> p[s].confined && p[s].resumed
}

} // verus!

/// Which way a request took. For the log.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SasPath {
    /// The process was started in the session.
    Process,
    /// `SendSAS(FALSE)`.
    Console,
    /// One runs in the session already.
    Running,
    /// No way reaches it: an RDP session with nobody signed in, or a session
    /// that is not in the last reading.
    None,
    Failed(OsError),
}

/// The sessions with a process, as the supervisor keeps them.
#[verus_verify]
pub struct Running {
    /// Session, and when it was started.
    list: Vec<(u32, Millis)>,
}

verus! {

impl Running {
    pub closed spec fn agrees(&self, p: SasProcesses) -> bool {
        &&& self.list@.map_values(|r: (u32, Millis)| r.0).no_duplicates()
        &&& forall|s: u32| #[trigger]
            p.dom().contains(s) <==> exists|i: int|
                0 <= i < self.list@.len() && (#[trigger] self.list@[i]).0 == s
        &&& forall|i: int|
            0 <= i < self.list@.len() ==> p[(#[trigger] self.list@[i]).0].started == self.list@[i].1
    }
}

/// The time at which the end of the first process is due.
pub open spec fn sas_due(p: SasProcesses, t: Option<Millis>) -> bool {
    match t {
        Some(t) => {
            &&& exists|s: u32| #[trigger]
                p.dom().contains(s) && !p[s].ending && t == p[s].started + SAS_LIMIT
            &&& forall|s: u32| #[trigger]
                p.dom().contains(s) && !p[s].ending ==> t <= p[s].started + SAS_LIMIT
        },
        None => forall|s: u32| #[trigger] p.dom().contains(s) ==> p[s].ending,
    }
}

} // verus!

#[verus_verify]
impl Running {
    #[verus_spec(r => ensures r.agrees(Map::empty()))]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        unimplemented!()
    }

    /// Carries out a request for `session`. `reading` is the last one that did not
    /// fail.
    #[verus_spec(r =>
    requires
            old(self).agrees(old(os).sas()),
        sas_ok(old(os).sas()),
        l3_nothing_inheritable(old(os).world()),
        !old(os).world().stopping,
    ensures
            final(self).agrees(final(os).sas()),
        final(os).world() == old(os).world(),
        sas_ok(final(os).sas()),
        match r {
            SasPath::Process => {
                &&& t1_may_start(*reading, old(os).sas(), session)
                &&& final(os).sas() == old(os).sas().insert(
                    session,
                    SasProcess {
                        started: old(os).world().now,
                        confined: true,
                        resumed: true,
                        ending: false,
                    },
                )
            },
            SasPath::Console => t1_may_call(*reading, session) && final(os).sas() == old(os).sas(),
            SasPath::Running => old(os).sas().dom().contains(session) && final(os).sas() == old(
                os,
            ).sas(),
            SasPath::None => !old(os).sas().dom().contains(session) && !t1_may_start(*reading, old(os).sas(), session) && !t1_may_call(
                *reading,
                session,
            ) && final(os).sas() == old(os).sas(),
            SasPath::Failed(_) => t1_may_start(*reading, old(os).sas(), session) && final(os).sas() == old(os).sas(),
        },
)]
    pub fn request<O: SasOs>(&mut self, os: &mut O, reading: &Reading, session: u32) -> SasPath {
        unimplemented!()
    }

    /// The process in `session` has exited.
    #[verus_spec(
        requires
            old(self).agrees(old(os).sas()),
            sas_ok(old(os).sas()),
        ensures
            final(self).agrees(final(os).sas()),
            sas_ok(final(os).sas()),
            final(os).world() == old(os).world(),
            final(os).sas() == old(os).sas().remove(session),
    )]
    pub fn exited<O: SasOs>(&mut self, os: &mut O, session: u32) {
        unimplemented!()
    }

    /// In each step of the supervisor: ends what has run for too long. The
    /// supervisor waits no longer than until `r`.
    #[verus_spec(r =>
        requires
            old(self).agrees(old(os).sas()),
            sas_ok(old(os).sas()),
            forall|s: u32| #[trigger]
                old(os).sas().dom().contains(s) ==> old(os).sas()[s].started <= old(os).world().now,
        ensures
            final(self).agrees(final(os).sas()),
            sas_ok(final(os).sas()),
            final(os).world() == old(os).world(),
            final(os).sas().dom() == old(os).sas().dom(),
            forall|s: u32| #[trigger]
                final(os).sas().dom().contains(s) ==> {
                    let (a, b) = (old(os).sas()[s], final(os).sas()[s]);
                    // T-1: at the first step past the limit.
                    b == SasProcess {
                        ending: a.ending || old(os).world().now >= a.started + SAS_LIMIT,
                        ..a
                    }
                },
            sas_due(final(os).sas(), r),
    )]
    pub fn step<O: SasOs>(&mut self, os: &mut O) -> Option<Millis> {
        unimplemented!()
    }
}
