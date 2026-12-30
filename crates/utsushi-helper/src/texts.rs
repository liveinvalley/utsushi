//! A clipboard text as utsushi has it (UTF-8, LF) and as Windows has it
//! (`CF_UNICODETEXT`: UTF-16, CR LF, a null at the end). No Windows code, so that
//! it is tested on Linux.

use utsushi_ipc::input::MAX_CLIPBOARD_TEXT;

/// More code units than this are more than [`MAX_CLIPBOARD_TEXT`] bytes for
/// certain: each is at least a byte, but for the CR of a line end.
pub const MAX_UNITS: usize = 2 * MAX_CLIPBOARD_TEXT;

/// The text is longer than [`MAX_CLIPBOARD_TEXT`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLong;

/// For Windows: up to the first null, with one at the end.
pub fn to_windows(text: &str) -> Vec<u16> {
    let mut units = Vec::with_capacity(text.len() + 1);
    let mut last = 0;
    for unit in text.encode_utf16().take_while(|&u| u != 0) {
        if unit == u16::from(b'\n') && last != u16::from(b'\r') {
            units.push(u16::from(b'\r'));
        }
        units.push(unit);
        last = unit;
    }
    units.push(0);
    units
}

/// From Windows: `units` up to the first null. Half of a surrogate pair becomes
/// U+FFFD.
pub fn from_windows(units: &[u16]) -> Result<String, TooLong> {
    let end = units.iter().position(|&u| u == 0);
    let units = &units[..end.unwrap_or(units.len())];
    if units.len() > MAX_UNITS {
        return Err(TooLong);
    }
    let text = String::from_utf16_lossy(units).replace("\r\n", "\n");
    if text.len() > MAX_CLIPBOARD_TEXT {
        return Err(TooLong);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn line_ends_and_the_null() {
        for (ours, windows) in [
            ("", "\0"),
            ("日本語\n二", "日本語\r\n二\0"),
            ("\n\n", "\r\n\r\n\0"),
            // A CR of its own stays, and so does a pair.
            ("a\rb", "a\rb\0"),
            ("😀", "😀\0"),
        ] {
            assert_eq!(to_windows(ours), units(windows));
            assert_eq!(from_windows(&units(windows)), Ok(ours.to_owned()));
        }
        assert_eq!(to_windows("a\r\nb\0c"), units("a\r\nb\0"));
        // What lies behind the null in the memory is not the text's.
        assert_eq!(from_windows(&units("a\0b")), Ok("a".into()));
        assert_eq!(from_windows(&[0xD83D, 0x61]), Ok("\u{FFFD}a".into()));
    }

    #[test]
    fn the_limit_counts_bytes_of_utf_8() {
        let full = units(&"a".repeat(MAX_CLIPBOARD_TEXT));
        assert_eq!(from_windows(&full).map(|t| t.len()), Ok(MAX_CLIPBOARD_TEXT));
        let over = units(&"あ".repeat(MAX_CLIPBOARD_TEXT / 3 + 1));
        assert_eq!(from_windows(&over), Err(TooLong));
        let lines = units(&"\r\n".repeat(MAX_CLIPBOARD_TEXT));
        assert!(from_windows(&lines).is_ok());
        assert_eq!(from_windows(&vec![0x61; MAX_UNITS + 1]), Err(TooLong));
    }
}
