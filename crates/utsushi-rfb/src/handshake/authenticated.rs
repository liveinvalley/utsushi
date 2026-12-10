//! The proof that a handshake succeeded (H-3).

use vstd::prelude::*;

/// Exists only after a successful VNC authentication. Server messages that
/// carry screen data or the server name need a reference to one
/// (`crate::server`). It holds no data at run time.
///
/// H-3: the only constructor is [`Authenticated::new`], visible only in the
/// `handshake` module; the fields are private, so no other code can make one.
// The fields are read by the proofs only.
#[verus_verify]
#[allow(dead_code)]
pub struct Authenticated {
    password: Ghost<Seq<u8>>,
    challenge: Ghost<Seq<u8>>,
}

verus! {

impl Authenticated {
    /// The password the server checked against.
    pub closed spec fn password(&self) -> Seq<u8> {
        self.password@
    }

    /// The challenge the server sent.
    pub closed spec fn challenge(&self) -> Seq<u8> {
        self.challenge@
    }

    /// The response the client sent. The constructor requires it to be the
    /// correct one, so it is that response, and the value needs no field.
    pub closed spec fn response(&self) -> Seq<u8> {
        super::expected_response(self.password@, self.challenge@)
    }

    /// H-3: the constructor, called by the handshake on success only.
    pub(super) fn new(
        Ghost(password): Ghost<Seq<u8>>,
        Ghost(challenge): Ghost<Seq<u8>>,
        Ghost(response): Ghost<Seq<u8>>,
    ) -> (auth: Self)
        requires
            response == super::expected_response(password, challenge),
        ensures
            auth.password() == password,
            auth.challenge() == challenge,
            auth.response() == response,
    {
        Self { password: Ghost(password), challenge: Ghost(challenge) }
    }

    /// Every value of this type stands for a correct response (H-2, H-3).
    pub proof fn lemma_response_correct(&self)
        ensures
            self.response() == super::expected_response(self.password(), self.challenge()),
    {
    }
}

} // verus!
