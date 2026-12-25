//! L-7: what the service reports to the service control manager.

use vstd::prelude::*;

#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceState {
    StartPending,
    Running,
    StopPending,
    Stopped,
}

/// One `SetServiceStatus` call.
#[verus_verify]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub state: ServiceState,
    /// Stop, shutdown and session notifications are accepted; else nothing.
    pub accepts_controls: bool,
    /// The service-specific exit code; 0 is success.
    pub exit: u32,
}

/// Session notifications are accepted. Only [`Status::running`] makes one, so
/// that the console cannot be read before (L-7).
#[verus_verify]
pub struct Accepting {
    _made_by_running: (),
}

verus! {

pub open spec fn stopped(reports: Seq<Report>) -> bool {
    exists|i: int| 0 <= i < reports.len() && #[trigger] reports[i].state is Stopped
}

/// L-7, for one report after `reports`:
///
/// - nothing after `STOPPED`: "any subsequent calls can cause the process to
///   crash" (SetServiceStatus);
/// - no controls are accepted while start is pending;
/// - an exit code comes only with `STOPPED`.
pub open spec fn l7_may_report(reports: Seq<Report>, r: Report) -> bool {
    &&& !stopped(reports)
    &&& r.accepts_controls <==> r.state is Running
    &&& r.exit != 0 ==> r.state is Stopped
}

/// The status handle: a value exists only after
/// `RegisterServiceCtrlHandlerExW` returned it (L-7, "only after
/// registration").
pub trait StatusOs {
    /// The reports made, whether Windows took them or not.
    spec fn reports(&self) -> Seq<Report>;

    /// `SetServiceStatus`.
    fn report(&mut self, r: Report) -> (accepted: bool)
        requires
            l7_may_report(old(self).reports(), r),
        ensures
            final(self).reports() == old(self).reports().push(r),
    ;
}

/// The reporter that the service's main thread and the control handler share,
/// behind a lock that is held for the length of each call.
pub struct Status<O: StatusOs> {
    os: O,
    stopped: bool,
}

impl<O: StatusOs> Status<O> {
    pub closed spec fn reports(&self) -> Seq<Report> {
        self.os.reports()
    }

    /// The flag says whether `STOPPED` was reported.
    pub closed spec fn wf(&self) -> bool {
        self.stopped == stopped(self.os.reports())
    }
}

} // verus!

#[verus_verify]
impl<O: StatusOs> Status<O> {
    /// Reports `START_PENDING`.
    #[verus_spec(r =>
        requires
            os.reports().len() == 0,
        ensures
            r.wf(),
            r.reports() == seq![
                Report { state: ServiceState::StartPending, accepts_controls: false, exit: 0 },
            ],
    )]
    pub fn new(os: O) -> Self {
        let mut os = os;
        os.report(Report {
            state: ServiceState::StartPending,
            accepts_controls: false,
            exit: 0,
        });
        proof! { assert(os.reports() =~= seq![Report { state: ServiceState::StartPending, accepts_controls: false, exit: 0 }]); }
        Self { os, stopped: false }
    }

    /// Reports `RUNNING`. `None`: Windows refused the report, so that nothing
    /// is accepted; the service then stops as a failure.
    #[verus_spec(r =>
        requires
            old(self).wf(),
            !stopped(old(self).reports()),
        ensures
            final(self).wf(),
            final(self).reports() == old(self).reports().push(
                Report { state: ServiceState::Running, accepts_controls: true, exit: 0 },
            ),
    )]
    pub fn running(&mut self) -> Option<Accepting> {
        let ok = self.os.report(Report {
            state: ServiceState::Running,
            accepts_controls: true,
            exit: 0,
        });
        if ok {
            Some(Accepting {
                _made_by_running: (),
            })
        } else {
            None
        }
    }

    /// Reports `STOP_PENDING`, unless the service has stopped meanwhile.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).reports() == if stopped(old(self).reports()) {
                old(self).reports()
            } else {
                old(self).reports().push(
                    Report { state: ServiceState::StopPending, accepts_controls: false, exit: 0 },
                )
            },
    )]
    pub fn stop_pending(&mut self) {
        if !self.stopped {
            self.os.report(Report {
                state: ServiceState::StopPending,
                accepts_controls: false,
                exit: 0,
            });
        }
    }

    /// Reports `STOPPED`, once. `failed`: the service did not start, or ended
    /// without being asked to. The exit code is then not 0, so that the
    /// recovery actions run.
    #[verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            stopped(final(self).reports()),
            if stopped(old(self).reports()) {
                final(self).reports() == old(self).reports()
            } else {
                &&& final(self).reports().len() == old(self).reports().len() + 1
                &&& final(self).reports().drop_last() == old(self).reports()
                &&& final(self).reports().last().state is Stopped
                &&& final(self).reports().last().exit != 0 <==> failed
            },
    )]
    pub fn stopped(&mut self, failed: bool) {
        if !self.stopped {
            self.os.report(Report {
                state: ServiceState::Stopped,
                accepts_controls: false,
                exit: if failed { 1 } else { 0 },
            });
            self.stopped = true;
            proof! { let r = self.os.reports(); assert(r[r.len() - 1].state is Stopped); assert(r.drop_last() =~= old(self).os.reports()); }
        }
    }
}
