//! Serialiser for client messages. The server never sends them; the test
//! client of stage 4 and the round-trip property P-5 use it.
//!
//! P-5 (P1 instruction §4.2) is the `ensures` of [`ClientMessage::serialize`]
//! together with the P-5 `ensures` of `parse::parse_client_message`: the
//! serialiser writes an encoding of the message, and the parser returns the
//! same message for any encoding at the start of its buffer.

use vstd::prelude::*;

use crate::messages::*;

/// The big-endian bytes of `x`.
#[verus_spec(r =>
    ensures
        be_u16(r@, 0) == x as int,
)]
fn be16(x: u16) -> [u8; 2] {
    [(x / 0x100) as u8, (x % 0x100) as u8]
}

/// The big-endian bytes of `x`.
#[verus_spec(r =>
    ensures
        be_u32(r@, 0) == x as int,
)]
fn be32(x: u32) -> [u8; 4] {
    let hi = be16((x / 0x1_0000) as u16);
    let lo = be16((x % 0x1_0000) as u16);
    [hi[0], hi[1], lo[0], lo[1]]
}

/// The big-endian two's-complement bytes of `x`.
#[verus_spec(r =>
    ensures
        be_i32(r@, 0) == x as int,
)]
fn be32_signed(x: i32) -> [u8; 4] {
    let u: u32 = if x < 0 {
        (x as i64 + 0x1_0000_0000i64) as u32
    } else {
        x as u32
    };
    be32(u)
}

#[verus_spec(r =>
    ensures
        r == (if b { 1u8 } else { 0u8 }),
)]
fn flag(b: bool) -> u8 {
    if b { 1 } else { 0 }
}

verus! {

/// `s[i..i + k]` holds the same bytes as `a`, so the fields read there agree.
proof fn lemma_fields_at(s: Seq<u8>, i: int, a: Seq<u8>)
    requires
        0 <= i,
        i + a.len() <= s.len(),
        forall|j: int| 0 <= j < a.len() ==> #[trigger] s[i + j] == a[j],
    ensures
        a.len() >= 2 ==> be_u16(s, i) == be_u16(a, 0),
        a.len() >= 4 ==> be_u32(s, i) == be_u32(a, 0),
        a.len() >= 4 ==> be_i32(s, i) == be_i32(a, 0),
{
    if a.len() >= 2 {
        assert(s[i + 0] == a[0] && s[i + 1] == a[1]);
    }
    if a.len() >= 4 {
        assert(s[i + 2] == a[2] && s[i + 3] == a[3]);
    }
}

impl ClientMessage {

    /// The encoding of the message.
    fn encoding(&self) -> (e: Vec<u8>)
        requires
            within_limits(*self),
        ensures
            e@.len() > 0,
            encodes(*self, e@),
            canonical(*self, e@),
    {
        let mut e: Vec<u8> = Vec::new();
        match self {
            ClientMessage::SetPixelFormat(f) => {
                let r = be16(f.red_max);
                let g = be16(f.green_max);
                let b = be16(f.blue_max);
                let bytes: [u8; 20] = [
                    0,
                    0,
                    0,
                    0,
                    f.bits_per_pixel,
                    f.depth,
                    flag(f.big_endian),
                    flag(f.true_colour),
                    r[0],
                    r[1],
                    g[0],
                    g[1],
                    b[0],
                    b[1],
                    f.red_shift,
                    f.green_shift,
                    f.blue_shift,
                    0,
                    0,
                    0,
                ];
                append(&mut e, &bytes);
                assert(e@.subrange(4, 20)[4] == r[0] && e@.subrange(4, 20)[5] == r[1]);
                assert(e@.subrange(4, 20)[6] == g[0] && e@.subrange(4, 20)[7] == g[1]);
                assert(e@.subrange(4, 20)[8] == b[0] && e@.subrange(4, 20)[9] == b[1]);
            },
            ClientMessage::SetEncodings(encodings) => {
                let count = be16(encodings.len() as u16);
                let header: [u8; 4] = [2, 0, count[0], count[1]];
                append(&mut e, &header);
                let mut i: usize = 0;
                while i < encodings.len()
                    invariant
                        i <= encodings@.len() <= MAX_ENCODINGS,
                        e@.len() == 4 + 4 * i,
                        e@[0] == 2,
                        e@[1] == 0,
                        be_u16(e@, 2) == encodings@.len(),
                        forall|k: int|
                            0 <= k < i ==> #[trigger] be_i32(e@, 4 + 4 * k) == encodings@[k] as int,
                    decreases encodings@.len() - i,
                {
                    let ghost old_e = e@;
                    let bytes = be32_signed(encodings[i]);
                    append(&mut e, &bytes);
                    proof {
                        lemma_fields_at(e@, 0, old_e.subrange(0, 4));
                        lemma_fields_at(e@, 4 + 4 * i, bytes@);
                        assert forall|k: int| 0 <= k < i + 1 implies #[trigger] be_i32(
                            e@,
                            4 + 4 * k,
                        ) == encodings@[k] as int by {
                            if k < i {
                                lemma_fields_at(e@, 4 + 4 * k, old_e.subrange(4 + 4 * k, 8 + 4 * k));
                                lemma_fields_at(old_e, 4 + 4 * k, old_e.subrange(4 + 4 * k, 8 + 4 * k));
                            }
                        }
                    }
                    i += 1;
                }
            },
            ClientMessage::FramebufferUpdateRequest { incremental, x, y, width, height } => {
                let xb = be16(*x);
                let yb = be16(*y);
                let wb = be16(*width);
                let hb = be16(*height);
                let bytes: [u8; 10] = [
                    3,
                    flag(*incremental),
                    xb[0],
                    xb[1],
                    yb[0],
                    yb[1],
                    wb[0],
                    wb[1],
                    hb[0],
                    hb[1],
                ];
                append(&mut e, &bytes);
            },
            ClientMessage::KeyEvent { down, keysym } => {
                let k = be32(*keysym);
                let bytes: [u8; 8] = [4, flag(*down), 0, 0, k[0], k[1], k[2], k[3]];
                append(&mut e, &bytes);
            },
            ClientMessage::PointerEvent { button_mask, x, y } => {
                let xb = be16(*x);
                let yb = be16(*y);
                let bytes: [u8; 6] = [5, *button_mask, xb[0], xb[1], yb[0], yb[1]];
                append(&mut e, &bytes);
            },
            ClientMessage::ClientCutText(text) => {
                let l = be32(text.len() as u32);
                let header: [u8; 8] = [6, 0, 0, 0, l[0], l[1], l[2], l[3]];
                append(&mut e, &header);
                append(&mut e, text.as_slice());
                assert(e@.subrange(8, e@.len() as int) =~= text@);
            },
            ClientMessage::ExtendedKeyEvent { down, keysym, keycode } => {
                let s = be32(*keysym);
                let c = be32(*keycode);
                let bytes: [u8; 12] = [
                    255,
                    0,
                    0,
                    flag(*down),
                    s[0],
                    s[1],
                    s[2],
                    s[3],
                    c[0],
                    c[1],
                    c[2],
                    c[3],
                ];
                append(&mut e, &bytes);
            },
        }
        e
    }
}

} // verus!

#[verus_verify]
impl ClientMessage {
    /// Appends the encoding of the message to `out`: an encoding as defined
    /// by `messages::encodes`, with zero padding and flags of 0 or 1.
    #[verus_spec(
        requires
            within_limits(*self),
        ensures
            final(out)@.len() > old(out)@.len(),
            final(out)@.subrange(0, old(out)@.len() as int) == old(out)@,
            encodes(*self, final(out)@.subrange(old(out)@.len() as int, final(out)@.len() as int)),
            canonical(*self, final(out)@.subrange(old(out)@.len() as int, final(out)@.len() as int)),
    )]
    pub fn serialize(&self, out: &mut Vec<u8>) {
        let e = self.encoding();
        proof_decl! { let ghost before = out@; }
        append(out, e.as_slice());
        proof! { assert(out@.subrange(0, before.len() as int) =~= before); }
        proof! { assert(out@.subrange(before.len() as int, out@.len() as int) =~= e@); }
    }
}
