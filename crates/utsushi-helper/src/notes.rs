//! The section of notes (P4 specifications §3.2): what the helper has down,
//! by item, in memory that outlives it. No Windows code, so that it is tested
//! on Linux.
//!
//! A place is one `u32`, written in one aligned store: a helper that dies
//! leaves it written or free. 0 is a free place. Only one helper at a time has
//! the section, and only its input thread uses it.

use std::ops::Deref;
use std::sync::atomic::{AtomicU32, Ordering};

use utsushi_os::helper::keymap::Item;

const FREE: u32 = 0;

const SCANCODE: u32 = 1 << 24;
const VIRTUAL: u32 = 2 << 24;
const UNICODE: u32 = 3 << 24;
const BUTTON: u32 = 4 << 24;
const EXTENDED: u32 = 1 << 16;

fn encode(item: Item) -> u32 {
    match item {
        Item::Scancode { code, extended } => {
            SCANCODE | if extended { EXTENDED } else { 0 } | u32::from(code)
        }
        Item::Virtual(vk) => VIRTUAL | u32::from(vk),
        Item::Unicode(unit) => UNICODE | u32::from(unit),
        Item::Button(button) => BUTTON | u32::from(button),
    }
}

/// `None`: a free place, or a value that names no item that can be sent.
fn decode(place: u32) -> Option<Item> {
    let value = place as u16;
    let item = match place & !0xFFFF {
        SCANCODE if value != 0 => Item::Scancode {
            code: value,
            extended: false,
        },
        k if k == SCANCODE | EXTENDED && value != 0 => Item::Scancode {
            code: value,
            extended: true,
        },
        VIRTUAL if (1..=254).contains(&value) => Item::Virtual(value),
        UNICODE => Item::Unicode(value),
        BUTTON if matches!(value, 1 | 2 | 4) => Item::Button(value as u8),
        _ => return None,
    };
    Some(item)
}

/// The notes in `M`, the memory of the section.
pub struct Notes<M>(M);

impl<M: Deref<Target = [AtomicU32]>> Notes<M> {
    pub fn new(places: M) -> Self {
        Self(places)
    }

    /// Writes the item into a free place, unless a place has it already.
    /// `false`: there is none free.
    pub fn note(&self, item: Item) -> bool {
        let mut free = None;
        for place in self.0.iter() {
            match decode(place.load(Ordering::SeqCst)) {
                Some(i) if i == item => return true,
                Some(_) => {}
                None => free = free.or(Some(place)),
            }
        }
        if let Some(place) = free {
            place.store(encode(item), Ordering::SeqCst);
        }
        free.is_some()
    }

    /// Frees the places of the item.
    pub fn unnote(&self, item: Item) {
        for place in self.0.iter() {
            if place.load(Ordering::SeqCst) == encode(item) {
                place.store(FREE, Ordering::SeqCst);
            }
        }
    }

    /// The items noted, each once, and how many places have a value that names
    /// none.
    pub fn named(&self) -> (Vec<Item>, usize) {
        let mut items = Vec::new();
        let mut unreadable = 0;
        for place in self.0.iter() {
            let value = place.load(Ordering::SeqCst);
            match decode(value) {
                Some(item) if !items.contains(&item) => items.push(item),
                None if value != FREE => unreadable += 1,
                _ => {}
            }
        }
        (items, unreadable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places<const N: usize>(values: [u32; N]) -> Box<[AtomicU32]> {
        values.map(AtomicU32::new).into()
    }

    /// Items that differ in one field only, and the largest values.
    const ITEMS: [Item; 8] = [
        Item::Scancode {
            code: 0x1D,
            extended: false,
        },
        Item::Scancode {
            code: 0x1D,
            extended: true,
        },
        Item::Virtual(0x1D),
        Item::Virtual(254),
        Item::Unicode(0),
        Item::Unicode(0xFFFF),
        Item::Button(1),
        Item::Button(4),
    ];

    #[test]
    fn the_next_helper_reads_what_the_last_one_noted() {
        let memory = places([0; 8]);
        let first = Notes::new(&*memory);
        for item in ITEMS {
            assert!(first.note(item) && first.note(item));
        }
        assert!(!first.note(Item::Button(2)), "all places are taken");
        assert_eq!(Notes::new(&*memory).named(), (ITEMS.to_vec(), 0));
        first.unnote(ITEMS[2]);
        assert!(first.note(Item::Button(2)), "its place is free again");
        for item in ITEMS {
            first.unnote(item);
        }
        let next = Notes::new(&*memory);
        assert_eq!(next.named(), (vec![Item::Button(2)], 0));
    }

    /// Memory that nobody of this version wrote: never an item that `SendInput`
    /// must not get, and no place is lost.
    #[test]
    fn a_value_that_names_no_item_is_a_free_place() {
        let bad = [
            1,
            SCANCODE,
            SCANCODE | EXTENDED,
            SCANCODE | 2 << 16 | 1,
            VIRTUAL,
            VIRTUAL | 255,
            VIRTUAL | EXTENDED | 1,
            BUTTON | 3,
            BUTTON | 0x101,
            5 << 24 | 1,
            u32::MAX,
        ];
        let n = bad.len();
        let notes = Notes::new(places(bad));
        assert_eq!(notes.named(), (vec![], n));
        for unit in 0..n as u16 {
            assert!(notes.note(Item::Unicode(unit)));
        }
        let (items, unreadable) = notes.named();
        assert_eq!((items.len(), unreadable), (n, 0));
    }
}
