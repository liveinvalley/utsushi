//! A script of keys and pointer moves for the client, one step a line:
//!
//! ```text
//! wait 500              milliseconds
//! text nihongo          the characters, one key each; with Shift where a US keyboard
//!                       needs it, as a client with such a keyboard sends them
//! key Return            one key, by name, as a single character or as 0x…
//! key Alt+y             several held together
//! move 960 540          the pointer
//! click 960 540         the left button, pressed and released there
//! ```
//!
//! Empty lines and lines that begin with `#` are left out.

use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Wait(Duration),
    /// Pressed in this order, released in the other.
    Keys(Vec<u32>),
    Pointer {
        x: u16,
        y: u16,
        click: bool,
    },
}

const SHIFT: u32 = 0xffe1;

/// The characters that a US keyboard has on the upper row of a key, besides capitals.
const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";

const NAMES: [(&str, u32); 19] = [
    ("Return", 0xff0d),
    ("Tab", 0xff09),
    ("Escape", 0xff1b),
    ("BackSpace", 0xff08),
    ("Delete", 0xffff),
    ("space", 0x20),
    ("Left", 0xff51),
    ("Up", 0xff52),
    ("Right", 0xff53),
    ("Down", 0xff54),
    ("Shift", SHIFT),
    ("Control", 0xffe3),
    ("Alt", 0xffe9),
    ("Super", 0xffeb),
    ("Zenkaku_Hankaku", 0xff2a),
    ("Henkan", 0xff23),
    ("Muhenkan", 0xff22),
    ("F4", 0xffc1),
    ("F5", 0xffc2),
];

fn keysym(name: &str) -> Result<u32, String> {
    if let Some(&(_, k)) = NAMES.iter().find(|(n, _)| *n == name) {
        return Ok(k);
    }
    if let Some(hex) = name.strip_prefix("0x") {
        return u32::from_str_radix(hex, 16).map_err(|_| format!("key: {name}"));
    }
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_graphic() => Ok(c as u32),
        _ => Err(format!("key: {name}")),
    }
}

pub fn parse(text: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        let number = |s: &str| {
            s.parse::<u16>()
                .map_err(|_| format!("not a number: {line}"))
        };
        match word {
            "wait" => {
                let ms: u64 = rest.parse().map_err(|_| format!("not a number: {line}"))?;
                steps.push(Step::Wait(Duration::from_millis(ms)));
            }
            "text" => {
                for c in rest.chars() {
                    if !(c.is_ascii_graphic() || c == ' ') {
                        return Err(format!("text: only ASCII: {line}"));
                    }
                    steps.push(Step::Keys(
                        if c.is_ascii_uppercase() || SHIFTED.contains(c) {
                            vec![SHIFT, c as u32]
                        } else {
                            vec![c as u32]
                        },
                    ));
                }
            }
            "key" => {
                let keys: Result<Vec<u32>, String> = rest.split('+').map(keysym).collect();
                steps.push(Step::Keys(keys?));
            }
            "move" | "click" => {
                let (x, y) = rest.split_once(' ').ok_or(format!("x and y: {line}"))?;
                steps.push(Step::Pointer {
                    x: number(x)?,
                    y: number(y.trim())?,
                    click: word == "click",
                });
            }
            _ => return Err(format!("no such step: {line}")),
        }
    }
    Ok(steps)
}

fn key(down: bool, keysym: u32) -> Vec<u8> {
    let mut m = vec![4, u8::from(down), 0, 0];
    m.extend(keysym.to_be_bytes());
    m
}

fn pointer(buttons: u8, x: u16, y: u16) -> Vec<u8> {
    let [a, b] = x.to_be_bytes();
    let [c, d] = y.to_be_bytes();
    vec![5, buttons, a, b, c, d]
}

/// The messages of a step, each with the time to wait after it. A person's keys do
/// not come all at once, and an input method may lose those that do.
pub fn messages(step: &Step) -> Vec<(Vec<u8>, Duration)> {
    let short = Duration::from_millis(30);
    match step {
        Step::Wait(time) => vec![(Vec::new(), *time)],
        Step::Keys(keys) => {
            let down = keys.iter().map(|k| key(true, *k));
            let up = keys.iter().rev().map(|k| key(false, *k));
            down.chain(up).map(|m| (m, short)).collect()
        }
        Step::Pointer { x, y, click } => {
            let buttons: &[u8] = if *click { &[0, 1, 0] } else { &[0] };
            buttons
                .iter()
                .map(|b| (pointer(*b, *x, *y), short * 3))
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_is_read() {
        let steps = parse("# unlock\nwait 500\n\ntext aB!\nkey Alt+y\nkey 0xff2a\nclick 10 20\n");
        assert_eq!(
            steps.unwrap(),
            [
                Step::Wait(Duration::from_millis(500)),
                Step::Keys(vec![0x61]),
                Step::Keys(vec![SHIFT, 0x42]),
                Step::Keys(vec![SHIFT, 0x21]),
                Step::Keys(vec![0xffe9, 0x79]),
                Step::Keys(vec![0xff2a]),
                Step::Pointer {
                    x: 10,
                    y: 20,
                    click: true
                },
            ]
        );
        for wrong in ["jump 1", "key Nothing", "move 1", "wait x", "text 日本"] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn keys_are_released_in_the_other_order() {
        let sent: Vec<Vec<u8>> = messages(&Step::Keys(vec![0xffe9, 0x79]))
            .into_iter()
            .map(|(m, _)| m)
            .collect();
        assert_eq!(
            sent,
            [
                [4, 1, 0, 0, 0, 0, 0xff, 0xe9],
                [4, 1, 0, 0, 0, 0, 0, 0x79],
                [4, 0, 0, 0, 0, 0, 0, 0x79],
                [4, 0, 0, 0, 0, 0, 0xff, 0xe9],
            ]
        );
    }
}
