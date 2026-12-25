//! The encoders of both directions: the other half of C-3.
//!
//! C-3 is the `ensures` of the encoders together with the C-3 `ensures` of
//! the decoders: an encoder appends exactly the encoding of the message, and
//! a decoder returns the same message, with its length, for any encoding at
//! the start of its buffer.

use super::*;
use crate::bytes::*;
use utsushi_fb::cursor::PointerShapeType;
use vstd::prelude::*;

/// Appends the frame header of a message of type `t` with `len` bytes of
/// payload.
#[verus_spec(
    ensures
        final(out)@ == old(out)@ + (crate::bytes::le16(t as int) + crate::bytes::le16(0)
            + crate::bytes::le32(len as int)),
)]
fn push_header(out: &mut Vec<u8>, t: u16, len: u32) {
    proof_decl! { let ghost before = out@; }
    push_u16(out, t);
    push_u16(out, 0);
    push_u32(out, len);
    proof! {
        assert(out@ =~= before + (le16(t as int) + le16(0) + le32(len as int)));
    }
}

/// Appends `bytes`.
#[verus_spec(
    ensures
        final(out)@ == old(out)@ + bytes@,
)]
fn push_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    proof_decl! { let ghost before = out@; }
    out.extend_from_slice(bytes);
    proof! {
        assert forall|i: int| 0 <= i < bytes@.len() implies #[trigger] out@[before.len() + i]
            == bytes@[i] by {
            assert(cloned(bytes@[i], out@[before.len() + i]));
        }
        assert(out@ =~= before + bytes@);
    }
}

#[verus_spec(
    requires
        m is Hello,
        helper_valid(*m),
    ensures
        final(out)@ == old(out)@ + helper_encoding(*m),
)]
fn encode_hello(m: &HelperMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let HelperMessage::Hello {
        codec_version,
        session_id,
        process_id,
    } = m
    {
        push_header(out, 1, 12);
        push_u32(out, *codec_version);
        push_u32(out, *session_id);
        push_u32(out, *process_id);
        proof! { assert(out@ =~= before + helper_encoding(*m)); }
    }
}

#[verus_spec(
    requires
        m is Pong,
        helper_valid(*m),
    ensures
        final(out)@ == old(out)@ + helper_encoding(*m),
)]
fn encode_pong(m: &HelperMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let HelperMessage::Pong { counter } = m {
        push_header(out, 2, 8);
        push_u64(out, *counter);
        proof! { assert(out@ =~= before + helper_encoding(*m)); }
    }
}

#[verus_spec(
    requires
        m is Arranged,
        helper_valid(*m),
    ensures
        final(out)@ == old(out)@ + helper_encoding(*m),
)]
fn encode_arranged(m: &HelperMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let HelperMessage::Arranged {
        arrangement,
        width,
        height,
        primary,
        outputs,
    } = m
    {
        proof! { super::decode::lemma_output_places_len(outputs@); }
        push_header(
            out,
            3,
            (ARRANGED_FIXED + OUTPUT_PLACE_LEN * outputs.len()) as u32,
        );
        push_u32(out, *arrangement);
        push_u32(out, *width);
        push_u32(out, *height);
        push_u32(out, *primary);
        push_output_places(out, outputs.as_slice());
        proof! { assert(out@ =~= before + helper_encoding(*m)); }
    }
}

#[verus_spec(
    requires
        m is BackendChanged,
        helper_valid(*m),
    ensures
        final(out)@ == old(out)@ + helper_encoding(*m),
)]
fn encode_backend_changed(m: &HelperMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let HelperMessage::BackendChanged(b) = m {
        push_header(out, 4, 4);
        push_u32(
            out,
            match b {
                Backend::Dxgi => 0,
                Backend::Gdi => 1,
            },
        );
        proof! { assert(out@ =~= before + helper_encoding(*m)); }
    }
}

#[verus_spec(
    requires
        m is DesktopSwitched,
        helper_valid(*m),
    ensures
        final(out)@ == old(out)@ + helper_encoding(*m),
)]
fn encode_desktop_switched(m: &HelperMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let HelperMessage::DesktopSwitched(d) = m {
        push_header(out, 5, 4);
        push_u32(
            out,
            match d {
                Desktop::Default => 0,
                Desktop::Winlogon => 1,
                Desktop::Other => 2,
            },
        );
        proof! { assert(out@ =~= before + helper_encoding(*m)); }
    }
}

#[verus_verify(spinoff_prover)]
#[verus_spec(
    requires
        m is CursorShape,
        helper_valid(*m),
    ensures
        final(out)@ == old(out)@ + helper_encoding(*m),
)]
fn encode_cursor_shape(m: &HelperMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let HelperMessage::CursorShape { info, buffer } = m {
        push_header(out, 6, (CURSOR_SHAPE_FIXED + buffer.len()) as u32);
        push_u32(
            out,
            match info.shape_type {
                PointerShapeType::Monochrome => 1,
                PointerShapeType::Color => 2,
                PointerShapeType::MaskedColor => 4,
            },
        );
        push_u32(out, info.width);
        push_u32(out, info.height);
        push_u32(out, info.pitch);
        push_u32(out, info.hot_x);
        push_u32(out, info.hot_y);
        proof! {
            let h = le16(6) + le16(0) + le32((CURSOR_SHAPE_FIXED + buffer@.len()) as int);
            let fixed = le32(shape_code(info.shape_type)) + le32(info.width as int) + le32(
                info.height as int,
            ) + le32(info.pitch as int) + le32(info.hot_x as int) + le32(info.hot_y as int);
            assert(out@ =~= before + (h + fixed));
        }
        proof_decl! { let ghost middle = out@; }
        push_bytes(out, buffer.as_slice());
        proof! {
            let h = le16(6) + le16(0) + le32((CURSOR_SHAPE_FIXED + buffer@.len()) as int);
            let fixed = le32(shape_code(info.shape_type)) + le32(info.width as int) + le32(
                info.height as int,
            ) + le32(info.pitch as int) + le32(info.hot_x as int) + le32(info.hot_y as int);
            assert(helper_payload(*m) == fixed + buffer@);
            assert(out@ =~= before + (h + (fixed + buffer@)));
        }
    }
}

#[verus_spec(
    requires
        m is CursorPos,
        helper_valid(*m),
    ensures
        final(out)@ == old(out)@ + helper_encoding(*m),
)]
fn encode_cursor_pos(m: &HelperMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let HelperMessage::CursorPos { x, y, visible } = m {
        push_header(out, 7, 12);
        push_i32(out, *x);
        push_i32(out, *y);
        push_u32(out, if *visible { 1 } else { 0 });
        proof! { assert(out@ =~= before + helper_encoding(*m)); }
    }
}

#[verus_spec(
    requires
        m is Log,
        helper_valid(*m),
    ensures
        final(out)@ == old(out)@ + helper_encoding(*m),
)]
fn encode_log(m: &HelperMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let HelperMessage::Log { level, text } = m {
        push_header(out, 8, (4 + text.len()) as u32);
        push_u32(
            out,
            match level {
                LogLevel::Error => 0,
                LogLevel::Warn => 1,
                LogLevel::Info => 2,
                LogLevel::Debug => 3,
                LogLevel::Trace => 4,
            },
        );
        push_bytes(out, text.as_slice());
        proof! { assert(out@ =~= before + helper_encoding(*m)); }
    }
}

#[verus_spec(
    requires
        m is Error,
        helper_valid(*m),
    ensures
        final(out)@ == old(out)@ + helper_encoding(*m),
)]
fn encode_error(m: &HelperMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let HelperMessage::Error { code, text } = m {
        push_header(out, 9, (4 + text.len()) as u32);
        push_u32(out, *code);
        push_bytes(out, text.as_slice());
        proof! { assert(out@ =~= before + helper_encoding(*m)); }
    }
}

#[verus_spec(
    requires
        m is Section,
    ensures
        final(out)@ == old(out)@ + service_encoding(*m),
)]
fn encode_service_section(m: &ServiceMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let ServiceMessage::Section {
        handle,
        generation,
        width,
        height,
        arrangement,
    } = m
    {
        push_header(out, 1, 24);
        push_u64(out, *handle);
        push_u32(out, *generation);
        push_u32(out, *width);
        push_u32(out, *height);
        push_u32(out, *arrangement);
        proof! { assert(out@ =~= before + service_encoding(*m)); }
    }
}

#[verus_spec(
    requires
        m is Key,
    ensures
        final(out)@ == old(out)@ + service_encoding(*m),
)]
fn encode_service_key(m: &ServiceMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let ServiceMessage::Key {
        connection,
        keysym,
        scancode,
        down,
    } = m
    {
        push_header(out, 6, 17);
        push_u64(out, *connection);
        push_u32(out, *keysym);
        let (code, present): (u32, u8) = match scancode {
            Some(c) => (*c, 2),
            None => (0, 0),
        };
        push_u32(out, code);
        out.push(present + if *down { 1 } else { 0 });
        proof! { assert(out@ =~= before + service_encoding(*m)); }
    }
}

#[verus_spec(
    requires
        m is Pointer,
    ensures
        final(out)@ == old(out)@ + service_encoding(*m),
)]
fn encode_service_pointer(m: &ServiceMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let ServiceMessage::Pointer {
        connection,
        x,
        y,
        buttons,
    } = m
    {
        push_header(out, 7, 13);
        push_u64(out, *connection);
        push_u16(out, *x);
        push_u16(out, *y);
        out.push(*buttons);
        proof! { assert(out@ =~= before + service_encoding(*m)); }
    }
}

#[verus_spec(
    requires
        m is ConnectionClosed,
    ensures
        final(out)@ == old(out)@ + service_encoding(*m),
)]
fn encode_service_connection_closed(m: &ServiceMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let ServiceMessage::ConnectionClosed { connection } = m {
        push_header(out, 8, 8);
        push_u64(out, *connection);
        proof! { assert(out@ =~= before + service_encoding(*m)); }
    }
}

verus! {

/// Appends the outputs of an `Arranged`.
fn push_output_places(out: &mut Vec<u8>, outputs: &[OutputPlace])
    ensures
        final(out)@ == old(out)@ + output_places_bytes(outputs@),
{
    let ghost before = out@;
    let mut i: usize = 0;
    proof {
        assert(out@ =~= before + output_places_bytes(outputs@.take(0)));
    }
    while i < outputs.len()
        invariant
            i <= outputs.len(),
            out@ == before + output_places_bytes(outputs@.take(i as int)),
        decreases outputs.len() - i,
    {
        let o = outputs[i];
        let ghost start = out@;
        push_u32(out, o.number);
        push_u32(out, o.at.x);
        push_u32(out, o.at.y);
        push_u32(out, o.at.w);
        push_u32(out, o.at.h);
        proof {
            let done = outputs@.take(i as int + 1);
            assert(done.drop_last() =~= outputs@.take(i as int));
            assert(done.last() == o);
            assert(out@ =~= start + output_place_bytes(o));
            assert(out@ =~= before + output_places_bytes(done));
        }
        i += 1;
    }
    proof {
        assert(outputs@.take(i as int) =~= outputs@);
    }
}

/// Appends the keys of a `ReleaseAll`.
fn push_held_keys(out: &mut Vec<u8>, keys: &[HeldKey])
    ensures
        final(out)@ == old(out)@ + held_keys_bytes(keys@),
{
    let ghost before = out@;
    let mut i: usize = 0;
    proof {
        assert(out@ =~= before + held_keys_bytes(keys@.take(0)));
    }
    while i < keys.len()
        invariant
            i <= keys.len(),
            out@ == before + held_keys_bytes(keys@.take(i as int)),
        decreases keys.len() - i,
    {
        let key = keys[i];
        let ghost start = out@;
        push_u32(out, key.keysym);
        let (code, present): (u32, u8) = match key.scancode {
            Some(c) => (c, 2),
            None => (0, 0),
        };
        push_u32(out, code);
        out.push(present + if key.shortcut { 1 } else { 0 });
        proof {
            let done = keys@.take(i as int + 1);
            assert(done.drop_last() =~= keys@.take(i as int));
            assert(done.last() == key);
            assert(out@ =~= start + held_key_bytes(key));
            assert(out@ =~= before + held_keys_bytes(done));
        }
        i += 1;
    }
    proof {
        assert(keys@.take(i as int) =~= keys@);
    }
}

} // verus!

#[verus_spec(
    requires
        m is ReleaseAll,
        service_valid(*m),
    ensures
        final(out)@ == old(out)@ + service_encoding(*m),
)]
fn encode_service_release_all(m: &ServiceMessage, out: &mut Vec<u8>) {
    proof_decl! { let ghost before = out@; }
    if let ServiceMessage::ReleaseAll { keys, buttons } = m {
        proof! { super::decode::lemma_held_keys_len(keys@); }
        push_header(out, 9, (1 + HELD_KEY_LEN * keys.len()) as u32);
        out.push(*buttons);
        push_held_keys(out, keys.as_slice());
        proof! { assert(out@ =~= before + service_encoding(*m)); }
    }
}

#[verus_verify]
impl HelperMessage {
    /// Appends the encoding of the message to `out`.
    #[verus_spec(
        requires
            helper_valid(*self),
        ensures
            final(out)@ == old(out)@ + helper_encoding(*self),
    )]
    pub fn encode(&self, out: &mut Vec<u8>) {
        match self {
            HelperMessage::Hello { .. } => encode_hello(self, out),
            HelperMessage::Pong { .. } => encode_pong(self, out),
            HelperMessage::Arranged { .. } => encode_arranged(self, out),
            HelperMessage::BackendChanged(_) => encode_backend_changed(self, out),
            HelperMessage::DesktopSwitched(_) => encode_desktop_switched(self, out),
            HelperMessage::CursorShape { .. } => encode_cursor_shape(self, out),
            HelperMessage::CursorPos { .. } => encode_cursor_pos(self, out),
            HelperMessage::Log { .. } => encode_log(self, out),
            HelperMessage::Error { .. } => encode_error(self, out),
        }
    }
}

#[verus_verify]
impl ServiceMessage {
    /// Appends the encoding of the message to `out`.
    #[verus_spec(
        requires
            service_valid(*self),
        ensures
            final(out)@ == old(out)@ + service_encoding(*self),
    )]
    pub fn encode(&self, out: &mut Vec<u8>) {
        proof_decl! { let ghost before = out@; }
        match self {
            ServiceMessage::Section { .. } => encode_service_section(self, out),
            ServiceMessage::Key { .. } => encode_service_key(self, out),
            ServiceMessage::Pointer { .. } => encode_service_pointer(self, out),
            ServiceMessage::ConnectionClosed { .. } => encode_service_connection_closed(self, out),
            ServiceMessage::Ping => {
                push_header(out, 2, 0);
                proof! { assert(out@ =~= before + service_encoding(*self)); }
            }
            ServiceMessage::StartCapture => {
                push_header(out, 3, 0);
                proof! { assert(out@ =~= before + service_encoding(*self)); }
            }
            ServiceMessage::StopCapture => {
                push_header(out, 4, 0);
                proof! { assert(out@ =~= before + service_encoding(*self)); }
            }
            ServiceMessage::RequestFull => {
                push_header(out, 5, 0);
                proof! { assert(out@ =~= before + service_encoding(*self)); }
            }
            ServiceMessage::ReleaseAll { .. } => encode_service_release_all(self, out),
            ServiceMessage::Shutdown => {
                push_header(out, 10, 0);
                proof! { assert(out@ =~= before + service_encoding(*self)); }
            }
        }
    }
}
