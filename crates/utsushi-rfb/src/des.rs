//! The one trusted function of P1 (P1 instruction §4.3): DES encryption of one
//! block, from the `des` crate (RustCrypto). Listed in
//! `verification-allowlist.txt`: third-party cipher.

use des::cipher::{BlockCipherEncrypt, KeyInit};
use vstd::prelude::*;

verus! {

/// DES encryption of an 8-byte block under an 8-byte key. Uninterpreted: the
/// proofs know only that the result is a function of key and block.
pub uninterp spec fn des_encrypt_spec(key: Seq<u8>, block: Seq<u8>) -> Seq<u8>;

} // verus!

/// The wrapper around the `des` crate.
#[verus_verify(external_body)]
#[verus_spec(r =>
    ensures
        r@ == des_encrypt_spec(key@, block@),
)]
pub fn des_encrypt(key: &[u8; 8], block: &[u8; 8]) -> [u8; 8] {
    let cipher = des::Des::new(&(*key).into());
    let mut b = (*block).into();
    cipher.encrypt_block(&mut b);
    b.into()
}

#[cfg(test)]
mod tests {
    use super::des_encrypt;

    /// The worked example of FIPS 46 found in most textbooks.
    #[test]
    fn known_answer() {
        let key = [0x13, 0x34, 0x57, 0x79, 0x9b, 0xbc, 0xdf, 0xf1];
        let plain = [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef];
        assert_eq!(
            des_encrypt(&key, &plain),
            [0x85, 0xe8, 0x13, 0x54, 0x0f, 0x0a, 0xb4, 0x05]
        );
    }
}
