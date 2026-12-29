//! `keysym_overrides` of a listener (P4 specifications §2.3): from keysyms to
//! keys, each by its name or its number.
//!
//! Nothing for a language is built in. A message quotes the left side of an
//! entry, as for any other key of the file, and nothing of the right side.

use toml::Value;
use utsushi_ipc::input::KeyCode;
use utsushi_rfb::keys::Override;

/// `<name> <value in hexadecimal>` in each line; `#` starts a comment.
const KEYSYMS: &str = include_str!("keysyms.txt");
const VIRTUAL_KEYS: &str = include_str!("virtual_keys.txt");

/// Each keysym comes once in the result, and each key can be injected:
/// `table_ok`, which `KeyPath::new` requires.
pub(super) fn parse_overrides(value: &Value) -> Result<Vec<Override>, String> {
    let entries = value
        .as_table()
        .ok_or("must be written [listener.keysym_overrides]")?;
    let mut table: Vec<Override> = Vec::new();
    for (left, right) in entries {
        let entry = parse_entry(left, right).map_err(|message| format!("{left:?}: {message}"))?;
        if table.iter().any(|e| e.keysym == entry.keysym) {
            return Err(format!(
                "{left:?}: another entry has the same keysym, by name or by number"
            ));
        }
        table.push(entry);
    }
    Ok(table)
}

fn parse_entry(left: &str, right: &Value) -> Result<Override, &'static str> {
    let keysym = keysym(left).ok_or(
        "is neither the X11 name of a keysym nor its number in hexadecimal, such as 0xff23",
    )?;
    let (key, repeat) = match right {
        Value::Table(table) => {
            if table
                .keys()
                .any(|k| !["key", "scancode", "repeat"].contains(&k.as_str()))
            {
                return Err("may have only key or scancode, and repeat");
            }
            let key = match (table.get("key"), table.get("scancode")) {
                (Some(key), None) => virtual_key(key)?,
                (None, Some(code)) => scan_code(code)?,
                _ => return Err("must have either key or scancode"),
            };
            let repeat = match table.get("repeat") {
                None => true,
                Some(repeat) => repeat.as_bool().ok_or("repeat must be true or false")?,
            };
            (key, repeat)
        }
        key => (virtual_key(key)?, true),
    };
    Ok(Override {
        keysym,
        key,
        repeat,
    })
}

/// A number needs its `0x`: `5` is the X11 name of a keysym.
fn keysym(text: &str) -> Option<u32> {
    match text.strip_prefix("0x") {
        // `from_str_radix` alone would take a sign.
        Some(hex) if hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
            u32::from_str_radix(hex, 16).ok()
        }
        Some(_) => None,
        None => number_of(KEYSYMS, text),
    }
}

fn virtual_key(value: &Value) -> Result<KeyCode, &'static str> {
    match value {
        Value::String(name) => number_of(VIRTUAL_KEYS, name),
        Value::Integer(n) => u32::try_from(*n).ok(),
        _ => None,
    }
    .and_then(|n| u8::try_from(n).ok())
    .filter(|vk| (1..=254).contains(vk))
    .map(KeyCode::Virtual)
    .ok_or("the key must be the name of a virtual key, or a number from 1 to 254")
}

/// A scan code of set 1. The modifiers become virtual keys, as those that a
/// client sends: each is one key, whichever way it came.
fn scan_code(value: &Value) -> Result<KeyCode, &'static str> {
    let key = match value.as_integer() {
        Some(0x2A) => KeyCode::Virtual(0xA0),
        Some(0x36) => KeyCode::Virtual(0xA1),
        Some(0x1D) => KeyCode::Virtual(0xA2),
        Some(0xE01D) => KeyCode::Virtual(0xA3),
        Some(0x38) => KeyCode::Virtual(0xA4),
        Some(0xE038) => KeyCode::Virtual(0xA5),
        Some(0xE05B) => KeyCode::Virtual(0x5B),
        Some(0xE05C) => KeyCode::Virtual(0x5C),
        Some(n @ 0x01..=0x7F) => KeyCode::Scan {
            code: n as u8,
            extended: false,
        },
        Some(n @ 0xE001..=0xE07F) => KeyCode::Scan {
            code: (n - 0xE000) as u8,
            extended: true,
        },
        _ => return Err("the scancode must be 0x01 to 0x7F, or 0xE001 to 0xE07F"),
    };
    Ok(key)
}

fn number_of(list: &str, name: &str) -> Option<u32> {
    list.lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once(' '))
        .find(|(n, _)| *n == name)
        .and_then(|(_, value)| u32::from_str_radix(value, 16).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sample for Japanese, as the documentation has it.
    pub(crate) fn documented_sample() -> String {
        let text = include_str!("../../../../docs/configuration.md");
        let from = text.find("[listener.keysym_overrides]").unwrap();
        let sample = &text[from..];
        sample[..sample.find("```").unwrap()].to_owned()
    }

    fn overrides(entries: &str) -> Result<Vec<Override>, String> {
        parse_overrides(&Value::Table(entries.parse().unwrap()))
    }

    fn one(entry: &str) -> Override {
        overrides(entry).unwrap()[0]
    }

    #[test]
    fn each_form() {
        let vk = KeyCode::Virtual;
        for (entry, keysym, key, repeat) in [
            ("Muhenkan = 'VK_NONCONVERT'", 0xFF22, vk(0x1D), true),
            ("0xff23 = 'VK_CONVERT'", 0xFF23, vk(0x1C), true),
            ("0xFF23 = 0xF2", 0xFF23, vk(0xF2), true),
            ("5 = 1", 0x35, vk(1), true),
            ("0x1000041 = 254", 0x0100_0041, vk(254), true),
            (
                "Zenkaku_Hankaku = { key = 'VK_KANJI', repeat = false }",
                0xFF2A,
                vk(0x19),
                false,
            ),
            ("a = { key = 7, repeat = true }", 0x61, vk(7), true),
            (
                "a = { scancode = 0x29 }",
                0x61,
                KeyCode::Scan {
                    code: 0x29,
                    extended: false,
                },
                true,
            ),
            (
                "a = { scancode = 0xE05D, repeat = false }",
                0x61,
                KeyCode::Scan {
                    code: 0x5D,
                    extended: true,
                },
                false,
            ),
            // The modifiers are one key, whichever way they came.
            ("a = { scancode = 0x1D }", 0x61, vk(0xA2), true),
            ("a = { scancode = 0xE05B }", 0x61, vk(0x5B), true),
        ] {
            let expected = Override {
                keysym,
                key,
                repeat,
            };
            assert_eq!(one(entry), expected, "{entry}");
        }
    }

    #[test]
    fn each_refusal() {
        const LEFT: &str =
            "is neither the X11 name of a keysym nor its number in hexadecimal, such as 0xff23";
        const KEY: &str = "the key must be the name of a virtual key, or a number from 1 to 254";
        const CODE: &str = "the scancode must be 0x01 to 0x7F, or 0xE001 to 0xE07F";
        const ONE: &str = "must have either key or scancode";
        for (left, right, message) in [
            ("Zenkaku", "'VK_BACK'", None),
            ("zenkaku", "'VK_BACK'", Some(LEFT)),
            ("65315", "'VK_BACK'", Some(LEFT)),
            ("0x", "'VK_BACK'", Some(LEFT)),
            ("0x100000000", "'VK_BACK'", Some(LEFT)),
            ("\"0x+1\"", "'VK_BACK'", Some(LEFT)),
            ("\"#\"", "'VK_BACK'", Some(LEFT)),
            ("a", "'VK_HIDDEN'", Some(KEY)),
            ("a", "'vk_back'", Some(KEY)),
            ("a", "0", Some(KEY)),
            ("a", "255", Some(KEY)),
            ("a", "-1", Some(KEY)),
            ("a", "true", Some(KEY)),
            ("a", "{ key = 0 }", Some(KEY)),
            ("a", "{ scancode = 0 }", Some(CODE)),
            ("a", "{ scancode = 0x80 }", Some(CODE)),
            ("a", "{ scancode = 0xE000 }", Some(CODE)),
            ("a", "{ scancode = 0xE080 }", Some(CODE)),
            ("a", "{ scancode = '0x29' }", Some(CODE)),
            ("a", "{ repeat = false }", Some(ONE)),
            ("a", "{ key = 1, scancode = 1 }", Some(ONE)),
            (
                "a",
                "{ key = 1, repeat = 0 }",
                Some("repeat must be true or false"),
            ),
            (
                "a",
                "{ key = 1, hidden = 0 }",
                Some("may have only key or scancode, and repeat"),
            ),
        ] {
            let expected = message.map(|m| format!("\"{}\": {m}", left.trim_matches('"')));
            assert_eq!(
                overrides(&format!("{left} = {right}")).err(),
                expected,
                "{left} = {right}"
            );
        }
        assert_eq!(
            parse_overrides(&Value::Integer(1)).err().unwrap(),
            "must be written [listener.keysym_overrides]"
        );
    }

    #[test]
    fn a_keysym_comes_once() {
        for entries in [
            "Muhenkan = 1\n0xff22 = 1",
            "0xff22 = 1\n0xFF22 = 2",
            // Two names of one keysym.
            "Henkan = 1\nHenkan_Mode = 1",
        ] {
            let message = overrides(entries).unwrap_err();
            assert!(message.ends_with("the same keysym, by name or by number"));
        }
    }

    /// Both lists can be read to the end, and no name comes twice.
    #[test]
    fn the_lists() {
        for (list, count, most) in [(KEYSYMS, 2_000, u32::MAX), (VIRTUAL_KEYS, 200, 254)] {
            let mut names = std::collections::BTreeSet::new();
            for line in list.lines().filter(|l| !l.starts_with('#')) {
                let (name, value) = line.split_once(' ').unwrap();
                let value = u32::from_str_radix(value, 16).unwrap();
                assert!((1..=most).contains(&value), "{line}");
                assert!(names.insert(name), "{line}");
            }
            assert!(names.len() > count);
        }
    }

    #[test]
    fn the_sample_of_the_documentation() {
        let file: toml::Table = documented_sample()
            .replace("[listener.", "[")
            .parse()
            .unwrap();
        let mut table = parse_overrides(&file["keysym_overrides"]).unwrap();
        table.sort_by_key(|e| e.keysym);
        let entry = |keysym, vk, repeat| Override {
            keysym,
            key: KeyCode::Virtual(vk),
            repeat,
        };
        assert_eq!(
            table,
            [
                entry(0xFF22, 0x1D, true),
                entry(0xFF23, 0x1C, true),
                entry(0xFF25, 0xF2, true),
                entry(0xFF27, 0xF2, true),
                entry(0xFF2A, 0x19, false),
            ]
        );
    }
}
