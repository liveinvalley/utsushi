//! Whether a key types a letter (P4 specifications §2.5). No Windows code, so
//! that it is tested on Linux.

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
