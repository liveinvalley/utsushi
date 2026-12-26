//! The one function that folds names. Verus does not know `str::to_lowercase`, so
//! this file is not verified (`verus-coverage-allowlist.txt`), and no proof
//! says anything of what it gives.

use crate::folded::Folded;

impl Folded {
    /// `str::to_lowercase`.
    pub fn new(name: &str) -> Self {
        Self {
            chars: name.to_lowercase().chars().collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fold(text: &str) -> String {
        Folded::new(text).chars.iter().collect()
    }

    /// For every character there is, alone: what no proof says of
    /// `str::to_lowercase`.
    #[test]
    fn every_character() {
        let mut depends_on_its_place = Vec::new();
        for c in (0..=u32::from(char::MAX)).filter_map(char::from_u32) {
            let folded = fold(c.encode_utf8(&mut [0; 4]));
            assert_eq!(fold(&folded), folded, "{c:?} twice");
            if c.is_ascii() {
                assert_eq!(folded, c.to_ascii_lowercase().to_string());
            }
            for (before, after) in [("a", ""), ("", "a"), ("a", "a"), ("1", "1")] {
                if fold(&format!("{before}{c}{after}")) != format!("{before}{folded}{after}") {
                    depends_on_its_place.push(c);
                    break;
                }
            }
        }
        assert_eq!(depends_on_its_place, ['Σ']);
    }

    #[test]
    fn names() {
        for (a, b) in [("Bob", "BOB"), ("Émile", "ÉMILE"), ("Ann Lee", "ann lee")] {
            assert_eq!(Folded::new(a), Folded::new(b));
        }
        assert_ne!(Folded::new("bob"), Folded::new("bobby"));
        assert_ne!(Folded::new("straße"), Folded::new("STRASSE"));
        assert!(Folded::new("").is_empty());
        assert!(!Folded::new(" ").is_empty());
    }
}
