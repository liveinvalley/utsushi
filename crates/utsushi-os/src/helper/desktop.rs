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
        Self {
            desktop: None,
            name: Vec::new(),
        }
    }

    /// The name of the desktop the thread was last attached to; empty before.
    #[verus_spec]
    pub fn name(&self) -> &Name {
        &self.name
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
        let d = match os.open_input_desktop() {
            Ok(d) => d,
            Err(e) => return Err(e),
        };
        let name = match os.name(&d) {
            Ok(n) => n,
            Err(e) => {
                os.close_desktop(d);
                proof! { assert(os.open() =~= old(os).open()); }
                return Err(e);
            }
        };
        if !always && self.desktop.is_some() && same(&name, &self.name) {
            os.close_desktop(d);
            proof! { assert(os.open() =~= old(os).open()); }
            return Ok(());
        }
        if let Err(e) = os.set_thread_desktop(&d) {
            os.close_desktop(d);
            proof! { assert(os.open() =~= old(os).open()); }
            return Err(e);
        }
        let before = self.desktop.take();
        self.name = name;
        if let Some(b) = before {
            os.close_desktop(b);
        }
        self.desktop = Some(d);
        proof! { assert(os.open() =~= Set::<int>::empty().insert(O::id(&d))); }
        Ok(())
    }
}

verus! {

fn same(a: &Name, b: &Name) -> (r: bool)
    ensures
        r <==> a@ == b@,
{
    if a.len() != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < a.len()
        invariant
            i <= a@.len(),
            a@.len() == b@.len(),
            forall|k: int| 0 <= k < i ==> a@[k] == b@[k],
        decreases a.len() - i,
    {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    assert(a@ =~= b@);
    true
}

} // verus!
