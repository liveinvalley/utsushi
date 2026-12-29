//! What the answers of Windows about a character mean (P4 specifications §2.5).
//! No Windows code, so that it is tested on Linux.

/// Shift, Ctrl and Alt from the high byte of `VkKeyScanExW`. `None`: the key
/// needs another state too, as Kana lock or one that the layout defines. No
/// shortcut can be told from such a key.
pub fn shift_state(needs: u8) -> Option<(bool, bool, bool)> {
    (needs & !7 == 0).then_some((needs & 1 != 0, needs & 2 != 0, needs & 4 != 0))
}

/// Whether these, typed without and with Shift, are the two cases of one
/// letter. Then a shortcut with the key is the same with either.
pub fn two_cases(plain: u16, shifted: u16) -> bool {
    let (Some(lower), Some(upper)) = (char::from_u32(plain.into()), char::from_u32(shifted.into()))
    else {
        // Half of a surrogate pair.
        return false;
    };
    lower != upper && lower.to_uppercase().eq([upper]) && upper.to_lowercase().eq([lower])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_beyond_shift_ctrl_and_alt_is_no_key() {
        assert_eq!(shift_state(0), Some((false, false, false)));
        assert_eq!(shift_state(1), Some((true, false, false)));
        assert_eq!(shift_state(6), Some((false, true, true)));
        for needs in 8..=u8::MAX {
            assert_eq!(shift_state(needs), None, "{needs}");
        }
    }

    #[test]
    fn letters_only() {
        let of = |a: char, b: char| two_cases(a as u16, b as u16);
        for (a, b) in [('a', 'A'), ('é', 'É'), ('я', 'Я')] {
            assert!(of(a, b));
        }
        // A digit, a sign, a character without cases, the AZERTY digit row
        // (é, 2), the Turkish i with its dot, one whose capital is two.
        for (a, b) in [
            ('1', '!'),
            ('-', '='),
            ('あ', 'あ'),
            ('é', '2'),
            ('i', 'İ'),
            ('ß', '?'),
            ('a', 'B'),
        ] {
            assert!(!of(a, b), "{a} {b}");
        }
        assert!(!two_cases(0xD83D, 0xDE00));
    }
}
