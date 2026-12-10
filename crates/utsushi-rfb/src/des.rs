//! The one trusted function of P1 (P1 instruction §4.3): DES encryption of one
//! block, from the `des` crate (RustCrypto). Listed in
//! `verification-allowlist.txt`: third-party cipher.

use vstd::prelude::*;

verus! {

/// DES encryption of an 8-byte block under an 8-byte key. Uninterpreted: the
/// proofs know only that the result is a function of key and block.
pub uninterp spec fn des_encrypt_spec(key: Seq<u8>, block: Seq<u8>) -> Seq<u8>;

/// The wrapper around the `des` crate.
#[verifier::external_body]
pub fn des_encrypt(key: &[u8; 8], block: &[u8; 8]) -> (r: [u8; 8])
    ensures
        r@ == des_encrypt_spec(key@, block@),
{
    unimplemented!()
}

} // verus!
