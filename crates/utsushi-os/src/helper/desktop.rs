//! H-3: the order of switching to a desktop and closing the one before.

use crate::service::os::OsError;
use vstd::prelude::*;

/// A desktop's name.
pub type Name = Vec<u16>;

verus! {

/// One thread's view of the desktops. The thread owns no window or hook.
pub trait DesktopOs {
    type Desktop;

    spec fn id(desktop: &Self::Desktop) -> int;

    /// The handles this thread has opened and not closed.
    spec fn open(&self) -> Set<int>;

    /// The one of them the thread is on; `None`: the desktop it started on.
    spec fn attached(&self) -> Option<int>;

    /// `OpenInputDesktop`.
    fn open_input_desktop(&mut self) -> (r: Result<Self::Desktop, OsError>)
        ensures
            final(self).attached() == old(self).attached(),
            match r {
                Ok(d) => !old(self).open().contains(Self::id(&d)) && final(self).open() == old(
                    self,
                ).open().insert(Self::id(&d)),
                Err(_) => final(self).open() == old(self).open(),
            },
    ;

    /// `GetUserObjectInformationW` with `UOI_NAME`.
    fn name(&mut self, desktop: &Self::Desktop) -> (r: Result<Name, OsError>)
        requires
            old(self).open().contains(Self::id(desktop)),
        ensures
            final(self).open() == old(self).open(),
            final(self).attached() == old(self).attached(),
    ;

    /// `SetThreadDesktop`.
    fn set_thread_desktop(&mut self, desktop: &Self::Desktop) -> (r: Result<(), OsError>)
        requires
            old(self).open().contains(Self::id(desktop)),
        ensures
            final(self).open() == old(self).open(),
            final(self).attached() == match r {
                Ok(()) => Some(Self::id(desktop)),
                Err(_) => old(self).attached(),
            },
    ;

    /// `CloseDesktop`. H-3: never the one the thread is on. "This function
    /// will fail if any thread in the calling process is using the specified
    /// desktop handle."
    fn close_desktop(&mut self, desktop: Self::Desktop)
        requires
            old(self).open().contains(Self::id(&desktop)),
            old(self).attached() != Some(Self::id(&desktop)),
        ensures
            final(self).open() == old(self).open().remove(Self::id(&desktop)),
            final(self).attached() == old(self).attached(),
    ;
}

/// The input desktop that a thread was last attached to. Never closed: the
/// handle goes with the process.
pub struct Attached<O: DesktopOs> {
    desktop: Option<O::Desktop>,
    name: Name,
}

impl<O: DesktopOs> Attached<O> {
    pub closed spec fn desktop(&self) -> Option<int> {
        match self.desktop {
            Some(d) => Some(O::id(&d)),
            None => None,
        }
    }

    /// The only handle open is the one the thread is on.
    pub open spec fn ok(&self, os: &O) -> bool {
        &&& os.attached() == self.desktop()
        &&& os.open() == match self.desktop() {
            Some(d) => Set::<int>::empty().insert(d),
            None => Set::<int>::empty(),
        }
    }
}

} // verus!

#[verus_verify]
impl<O: DesktopOs> Attached<O> {
    #[verus_spec(r =>
        requires
            os.attached() is None,
            os.open() == Set::<int>::empty(),
        ensures
            r.ok(os),
    )]
    pub fn new(os: &O) -> Self {
        let _ = os;
        unimplemented!()
    }

    /// Attaches the thread to the input desktop, always or only if its name
    /// changed. On every path the thread stays on an open handle, and no other
    /// one stays open.
    #[verus_spec(r =>
        requires
            old(self).ok(old(os)),
        ensures
            final(self).ok(final(os)),
            // A failure leaves the thread where it was.
            r is Err ==> final(self).desktop() == old(self).desktop(),
            r is Ok ==> final(self).desktop() is Some,
            r is Ok && always ==> final(self).desktop() != old(self).desktop(),
    )]
    pub fn attach(&mut self, os: &mut O, always: bool) -> Result<(), OsError> {
        let _ = (os, always);
        unimplemented!()
    }
}
