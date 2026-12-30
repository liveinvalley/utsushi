//! T-1, and L-3 for its start: Ctrl+Alt+Del (ADR-016, way B; P4 instruction
//! §3.4). Runs on the supervisor thread, like every start of a process.

use std::sync::Arc;

use super::os::*;
use super::supervisor::*;
#[cfg(verus_only)]
use utsushi_ipc::pairs::{keyed, once};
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
    /// Windows was asked, and says that it has every protection of ADR-016.
    pub checked: bool,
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
    /// `TokenUIAccess`, with the integrity level and with the default access list
    /// (ADR-016, protections 1 and 2).
    fn user_token(&mut self, session: u32) -> (r: Result<Self::UserToken, OsError>)
        ensures
            final(self).world() == old(self).world(),
            final(self).sas() == old(self).sas(),
            r matches Ok(t) ==> Self::user_token_session(&t) == session,
    ;

    /// `CreateProcessAsUserW`, suspended, with no handle to inherit, without a
    /// console, with the descriptor for process and thread, the start policy
    /// against extension points and DLLs of others, and the error mode (ADR-016,
    /// protections 1 to 5). L-3: nothing is inheritable at this moment.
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
                        checked: false,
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

    /// Reads the protections back from Windows: the descriptors of process and
    /// thread, and of its token the integrity level, the UIAccess flag and the
    /// default access list, and the policies (ADR-016, protections 1, 2 and 5).
    /// `Err`: one is missing, or could not be read.
    fn check_sas(&mut self, session: u32) -> (r: Result<(), OsError>)
        requires
            old(self).sas().dom().contains(session),
            !old(self).sas()[session].checked,
            !old(self).sas()[session].resumed,
        ensures
            final(self).world() == old(self).world(),
            final(self).sas() == match r {
                Ok(()) => old(self).sas().insert(
                    session,
                    SasProcess { checked: true, ..old(self).sas()[session] },
                ),
                Err(_) => old(self).sas(),
            },
    ;

    /// `ResumeThread`, as L-2 has it. Its exit is reported from now
    /// on. T-3: only what was checked runs.
    fn resume_sas(&mut self, session: u32) -> (r: Result<(), OsError>)
        requires
            old(self).sas().dom().contains(session),
            old(self).sas()[session].confined,
            old(self).sas()[session].checked,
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
    forall|s: u32| #[trigger] p.dom().contains(s) ==> p[s].confined && p[s].checked && p[s].resumed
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

/// What is known of a process that was started.
#[verus_verify]
#[derive(Clone, Copy)]
struct Started {
    at: Millis,
    /// It was told to end.
    ending: bool,
}

/// The sessions with a process, as the supervisor keeps them.
#[verus_verify]
pub struct Running {
    /// By session, each once.
    list: Vec<(u32, Started)>,
}

verus! {

impl Running {
    pub closed spec fn agrees(&self, p: SasProcesses) -> bool {
        &&& once(self.list@)
        &&& forall|s: u32| #[trigger] p.dom().contains(s) <==> keyed(self.list@, s)
        &&& forall|i: int|
            0 <= i < self.list@.len() ==> (#[trigger] self.list@[i]).1 == (Started {
                at: p[self.list@[i].0].started,
                ending: p[self.list@[i].0].ending,
            })
    }

    /// The place of `session`.
    fn place(&self, session: u32) -> (r: Option<usize>)
        ensures
            match r {
                Some(i) => i < self.list@.len() && self.list@[i as int].0 == session,
                None => !keyed(self.list@, session),
            },
    {
        let n = self.list.len();
        let mut i = 0;
        while i < n
            invariant
                n == self.list@.len(),
                i <= n,
                forall|j: int| 0 <= j < i ==> (#[trigger] self.list@[j]).0 != session,
            decreases n - i,
        {
            if self.list[i].0 == session {
                return Some(i);
            }
            i += 1;
        }
        None
    }
}

/// `find_session` of `utsushi-session`, for what a request asks.
fn entry(sessions: &[SessionInfo], id: u32) -> (r: Option<usize>)
    ensures
        match r {
            Some(k) => first_of_id(listed(sessions@), k as int) && sessions@[k as int].id == id,
            None => forall|k: int|
                0 <= k < sessions@.len() ==> (#[trigger] listed(sessions@)[k]).id != id,
        },
{
    let n = sessions.len();
    let mut i = 0;
    while i < n
        invariant
            n == sessions@.len(),
            i <= n,
            forall|k: int| 0 <= k < i ==> (#[trigger] listed(sessions@)[k]).id != id,
        decreases n - i,
    {
        if sessions[i].id == id {
            assert(listed(sessions@)[i as int].id == id);
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Whether the reading has the session, and whether somebody is signed in to it.
fn standing(reading: &Reading, session: u32) -> (r: (bool, bool))
    ensures
        r.0 == in_reading(*reading, session),
        r.1 == signed_in(*reading, session),
{
    let ghost list = listed(reading.sessions@);
    let Some(k) = entry(reading.sessions.as_slice(), session) else {
        return (false, false);
    };
    assert(list[k as int].id == session);
    // There is one first entry of an id.
    assert forall|i: int| #[trigger] first_of_id(list, i) && list[i].id == session implies i
        == k by {
        if i < k {
            assert(list[i].id != list[k as int].id);
        }
        if k < i {
            assert(list[k as int].id != list[i].id);
        }
    }
    let info = &reading.sessions[k];
    let state = match info.state {
        ConnectState::Active | ConnectState::Connected | ConnectState::Disconnected => true,
        ConnectState::Other => false,
    };
    assert(list[k as int].state == info.state);
    let user = info.user.is_some();
    proof {
        if in_reading(*reading, session) {
            let i = choose|i: int| #[trigger]
                first_of_id(list, i) && list[i].id == session && interactive_state(list[i].state);
            assert(i == k);
        }
        if signed_in(*reading, session) {
            let i = choose|i: int| #[trigger]
                first_of_id(list, i) && reading.sessions@[i].id == session
                    && reading.sessions@[i].user is Some;
            assert(list[i].id == session);
            assert(i == k);
        }
    }
    (session != 0 && session != u32::MAX && state, user)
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
        Running { list: Vec::new() }
    }

    /// Carries out a request for `session`. `reading` is the last one that did not
    /// fail. `now`: the clock, as last read.
    #[verus_spec(r =>
    requires
            old(self).agrees(old(os).sas()),
        sas_ok(old(os).sas()),
        l3_nothing_inheritable(old(os).world()),
        !old(os).world().stopping,
        now == old(os).world().now,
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
                        checked: true,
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
    pub fn request<O: SasOs>(
        &mut self,
        os: &mut O,
        reading: &Reading,
        session: u32,
        now: Millis,
    ) -> SasPath {
        if self.place(session).is_some() {
            return SasPath::Running;
        }
        let (there, signed_in) = standing(reading, session);
        if !there {
            return SasPath::None;
        }
        if !signed_in {
            if reading.console == Some(session) {
                os.send_sas_to_console(session, reading);
                return SasPath::Console;
            }
            return SasPath::None;
        }
        let token = match os.user_token(session) {
            Ok(token) => token,
            Err(e) => return SasPath::Failed(e),
        };
        if let Err(e) = os.create_sas(&token, reading) {
            return SasPath::Failed(e);
        }
        let ready = match os.confine_sas(session) {
            Ok(()) => os.check_sas(session),
            Err(e) => Err(e),
        };
        let ran = match ready {
            Ok(()) => os.resume_sas(session),
            Err(e) => Err(e),
        };
        if let Err(e) = ran {
            os.end_sas(session);
            proof! { assert(os.sas() =~= old(os).sas()); }
            return SasPath::Failed(e);
        }
        let started = Started {
            at: now,
            ending: false,
        };
        self.list.push((session, started));
        proof! {
            let (a, b) = (old(self).list@, self.list@);
            assert forall|i: int, j: int| 0 <= i < j < b.len() implies (#[trigger] b[i]).0 != (
            #[trigger] b[j]).0 by {
                assert(b[i] == a[i]);
                if j < a.len() {
                    assert(b[j] == a[j]);
                }
            }
            assert forall|s: u32| #[trigger] os.sas().dom().contains(s) <==> keyed(b, s) by {
                if keyed(a, s) {
                    let i = choose|i: int| 0 <= i < a.len() && (#[trigger] a[i]).0 == s;
                    assert(b[i].0 == s);
                }
                assert(b[a.len() as int].0 == session);
                if keyed(b, s) && s != session {
                    let i = choose|i: int| 0 <= i < b.len() && (#[trigger] b[i]).0 == s;
                    assert(a[i].0 == s);
                }
            }
            assert forall|i: int| 0 <= i < b.len() implies (#[trigger] b[i]).1 == (Started {
                at: os.sas()[b[i].0].started,
                ending: os.sas()[b[i].0].ending,
            }) by {
                if i < a.len() {
                    assert(b[i] == a[i]);
                    assert(a[i].0 != session);
                }
            }
            assert(os.sas() =~= old(os).sas().insert(
                session,
                SasProcess { started: now, confined: true, checked: true, resumed: true, ending: false },
            ));
        }
        SasPath::Process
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
        let Some(i) = self.place(session) else {
            proof! { assert(os.sas().remove(session) =~= os.sas()); }
            return;
        };
        os.reap_sas(session);
        self.list.remove(i);
        proof! {
            let (a, b) = (old(self).list@, self.list@);
            let from = |j: int| if j < i { j } else { j + 1 };
            assert forall|j: int| 0 <= j < b.len() implies #[trigger] b[j] == a[from(j)] by {}
            assert forall|j: int, k: int| 0 <= j < k < b.len() implies (#[trigger] b[j]).0 != (
            #[trigger] b[k]).0 by {
                assert(a[from(j)].0 != a[from(k)].0);
            }
            assert forall|j: int| 0 <= j < b.len() implies (#[trigger] b[j]).0 != session by {
                if j < i {
                    assert(a[j].0 != a[i as int].0);
                } else {
                    assert(a[i as int].0 != a[j + 1].0);
                }
            }
            assert forall|s: u32| #[trigger] os.sas().dom().contains(s) <==> keyed(b, s) by {
                if keyed(a, s) && s != session {
                    let j = choose|j: int| 0 <= j < a.len() && (#[trigger] a[j]).0 == s;
                    let k = if j < i { j } else { j - 1 };
                    assert(b[k].0 == s);
                }
                if keyed(b, s) {
                    let j = choose|j: int| 0 <= j < b.len() && (#[trigger] b[j]).0 == s;
                    assert(a[from(j)].0 == s);
                }
            }
        }
    }

    /// In each step of the supervisor: ends what has run for too long. The
    /// supervisor waits no longer than until `r`.
    #[verus_spec(r =>
        requires
            old(self).agrees(old(os).sas()),
            sas_ok(old(os).sas()),
            forall|s: u32| #[trigger]
                old(os).sas().dom().contains(s) ==> old(os).sas()[s].started <= old(os).world().now,
            old(os).world().now <= MAX_TIME,
            now == old(os).world().now,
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
    pub fn step<O: SasOs>(&mut self, os: &mut O, now: Millis) -> Option<Millis> {
        self.end_overdue(os, now);
        self.first_due(os)
    }
}

verus! {

pub open spec fn overdue(p: SasProcess, now: Millis) -> bool {
    now >= p.started + SAS_LIMIT
}

impl Running {
    /// The first half of [`Running::step`].
    fn end_overdue<O: SasOs>(&mut self, os: &mut O, now: Millis)
        requires
            old(self).agrees(old(os).sas()),
            sas_ok(old(os).sas()),
            now == old(os).world().now,
            now <= MAX_TIME,
        ensures
            final(self).agrees(final(os).sas()),
            final(os).world() == old(os).world(),
            final(os).sas().dom() == old(os).sas().dom(),
            forall|s: u32| #[trigger]
                final(os).sas().dom().contains(s) ==> final(os).sas()[s] == (SasProcess {
                    ending: old(os).sas()[s].ending || overdue(old(os).sas()[s], now),
                    ..old(os).sas()[s]
                }),
    {
        let ghost before = os.sas();
        let ghost list = self.list@;
        let n = self.list.len();
        let mut i = 0;
        while i < n
            invariant
                n == self.list@.len() == list.len(),
                i <= n,
                now <= MAX_TIME,
                self.agrees(os.sas()),
                sas_ok(before),
                os.world() == old(os).world(),
                os.sas().dom() == before.dom(),
                forall|j: int| 0 <= j < n ==> (#[trigger] self.list@[j]).0 == list[j].0,
                forall|j: int|
                    0 <= j < i ==> os.sas()[(#[trigger] self.list@[j]).0] == (SasProcess {
                        ending: before[self.list@[j].0].ending || overdue(
                            before[self.list@[j].0],
                            now,
                        ),
                        ..before[self.list@[j].0]
                    }),
                forall|j: int|
                    i <= j < n ==> os.sas()[(#[trigger] self.list@[j]).0] == before[self.list@[j].0],
            decreases n - i,
        {
            let (session, started) = self.list[i];
            let ghost (a, p) = (self.list@, os.sas());
            assert(keyed(a, session)) by {
                assert(a[i as int].0 == session);
            }
            assert(p.dom().contains(session));
            assert(p[session] == before[session]);
            if !started.ending && now >= started.at && now - started.at >= SAS_LIMIT {
                os.end_sas(session);
                self.list.set(i, (session, Started { at: started.at, ending: true }));
                proof {
                    let b = self.list@;
                    assert(os.sas().dom() =~= before.dom());
                    assert forall|j: int, k: int| 0 <= j < k < b.len() implies (#[trigger] b[j]).0
                        != (#[trigger] b[k]).0 by {
                        assert(a[j].0 != a[k].0);
                    }
                    assert forall|s: u32| #[trigger] keyed(b, s) <==> keyed(a, s) by {
                        if keyed(a, s) {
                            let j = choose|j: int| 0 <= j < a.len() && (#[trigger] a[j]).0 == s;
                            assert(b[j].0 == s);
                        }
                        if keyed(b, s) {
                            let j = choose|j: int| 0 <= j < b.len() && (#[trigger] b[j]).0 == s;
                            assert(a[j].0 == s);
                        }
                    }
                    assert forall|j: int| 0 <= j < b.len() && j != i implies (#[trigger] b[j])
                        == a[j] && b[j].0 != session by {
                        if j < i {
                            assert(a[j].0 != a[i as int].0);
                        } else {
                            assert(a[i as int].0 != a[j].0);
                        }
                    }
                }
            }
            i += 1;
        }
        proof {
            assert forall|s: u32| #[trigger] os.sas().dom().contains(s) implies os.sas()[s] == (
            SasProcess { ending: before[s].ending || overdue(before[s], now), ..before[s] }) by {
                assert(keyed(self.list@, s));
                let j = choose|j: int| 0 <= j < self.list@.len() && (#[trigger] self.list@[j]).0 == s;
                assert(self.list@[j].0 == s);
            }
        }
    }

    /// The second half.
    fn first_due<O: SasOs>(&self, _os: &O) -> (r: Option<Millis>)
        requires
            self.agrees(_os.sas()),
            forall|s: u32| #[trigger] _os.sas().dom().contains(s) ==> _os.sas()[s].started <= MAX_TIME,
        ensures
            sas_due(_os.sas(), r),
    {
        let ghost p = _os.sas();
        let n = self.list.len();
        let mut due: Option<Millis> = None;
        let mut i = 0;
        while i < n
            invariant
                n == self.list@.len(),
                i <= n,
                self.agrees(p),
                forall|s: u32| #[trigger] p.dom().contains(s) ==> p[s].started <= MAX_TIME,
                due matches Some(t) ==> exists|s: u32| #[trigger]
                    p.dom().contains(s) && !p[s].ending && t == p[s].started + SAS_LIMIT,
                forall|j: int|
                    0 <= j < i ==> (#[trigger] self.list@[j]).1.ending || (due matches Some(t) && t
                        <= self.list@[j].1.at + SAS_LIMIT),
            decreases n - i,
        {
            let (_session, started) = self.list[i];
            assert(keyed(self.list@, _session)) by {
                assert(self.list@[i as int].0 == _session);
            }
            assert(p.dom().contains(_session));
            if !started.ending {
                let at = started.at + SAS_LIMIT;
                let sooner = match due {
                    Some(t) => at < t,
                    None => true,
                };
                if sooner {
                    due = Some(at);
                }
            }
            i += 1;
        }
        proof {
            assert forall|s: u32| #[trigger] p.dom().contains(s) implies p[s].ending || (
            due matches Some(t) && t <= p[s].started + SAS_LIMIT) by {
                assert(keyed(self.list@, s));
                let j = choose|j: int| 0 <= j < self.list@.len() && (#[trigger] self.list@[j]).0 == s;
                assert(self.list@[j].1.at == p[s].started);
            }
        }
        due
    }
}

} // verus!

// ---- One turn of the supervisor thread ------------------------------------------------

/// What the supervisor thread is told beside [`Event`].
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SasNews {
    /// A client that may operate has asked for Ctrl+Alt+Del in this session.
    Asked { session: u32 },
    /// The process in this session has exited.
    Exited { session: u32 },
}

verus! {

/// What [`turn`] needs beyond [`SasOs`].
pub trait SasThread: SasOs {
    /// [`Supervisor::step`]. A method for what its `ensures` cannot say: it
    /// makes only the calls of [`ServiceOs`], and none of them touches a process
    /// of `sas()` or turns the clock back.
    fn supervise(&mut self, supervisor: &mut Supervisor<Self>) -> (r: bool)
        requires
            old(supervisor).wf(),
            running(old(supervisor).view(), old(self).world()) || over(
                old(supervisor).view(),
                old(self).world(),
            ),
        ensures
            final(supervisor).wf(),
            r ==> running(final(supervisor).view(), final(self).world()),
            !r ==> all_ended(final(self).world()),
            final(self).sas() == old(self).sas(),
            old(self).world().now <= final(self).world().now,
    ;

    /// [`ServiceOs::now`], which touches no process of `sas()`.
    fn clock(&mut self) -> (r: Millis)
        ensures
            old(self).world().now <= r <= MAX_TIME,
            final(self).world() == (World { now: r, ..old(self).world() }),
            final(self).sas() == old(self).sas(),
    ;

    /// What arrived, in its order. It ends a wait of [`ServiceOs::receive`],
    /// which then returns `None` before its time.
    fn news(&mut self) -> (r: Option<SasNews>)
        ensures
            final(self).world() == old(self).world(),
            final(self).sas() == old(self).sas(),
    ;

    /// The last reading of the session list that did not fail, if there was one.
    fn last_reading(&self) -> (r: Option<Arc<Reading>>)
        ensures
            r matches Some(reading) ==> listed(reading.sessions@) == self.world().sessions,
    ;

    /// For the log: what became of a request.
    fn took(&mut self, session: u32, path: SasPath)
        ensures
            final(self).world() == old(self).world(),
            final(self).sas() == old(self).sas(),
    ;

    /// [`ServiceOs::receive`] waits no longer than until `due`.
    fn wake_by(&mut self, due: Option<Millis>)
        ensures
            final(self).world() == old(self).world(),
            final(self).sas() == old(self).sas(),
    ;
}

/// Between two steps of the supervisor, until it has stopped.
pub open spec fn running(s: SupervisorView, w: World) -> bool {
    following(s, w) || ending(s, w)
}

} // verus!

/// One turn of the supervisor thread: a step of the supervisor, then one request
/// for Ctrl+Alt+Del or the exit of its process, then the end of one that has run
/// for too long. `false`: the service has stopped.
#[verus_spec(r =>
    requires
        old(supervisor).wf(),
        running(old(supervisor).view(), old(os).world()) || over(old(supervisor).view(), old(os).world()),
        old(sas).agrees(old(os).sas()),
        sas_ok(old(os).sas()),
        sas_started(old(os).sas(), old(os).world().now),
    ensures
        final(supervisor).wf(),
        r ==> running(final(supervisor).view(), final(os).world()),
        !r ==> all_ended(final(os).world()),
        final(sas).agrees(final(os).sas()),
        sas_ok(final(os).sas()),
        sas_started(final(os).sas(), final(os).world().now),
)]
pub fn turn<O: SasThread>(supervisor: &mut Supervisor<O>, sas: &mut Running, os: &mut O) -> bool {
    if !os.supervise(supervisor) {
        return false;
    }
    proof_decl! { let ghost w = os.world(); }
    let now = os.clock();
    proof! {
        lemma_clock(supervisor.view(), w, os.world());
    }
    match os.news() {
        Some(SasNews::Asked { session }) => {
            // At stop nothing is started any more.
            if !supervisor.is_stopping() {
                if let Some(reading) = os.last_reading() {
                    let path = sas.request(os, &reading, session, now);
                    os.took(session, path);
                }
            }
        }
        Some(SasNews::Exited { session }) => sas.exited(os, session),
        None => {}
    }
    let due = sas.step(os, now);
    os.wake_by(due);
    true
}

verus! {

/// No process was started later than now.
pub open spec fn sas_started(p: SasProcesses, now: Millis) -> bool {
    forall|s: u32| #[trigger] p.dom().contains(s) ==> p[s].started <= now
}

} // verus!
