// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! winit key → protocol key model adapter. The winit-free key model lives in
//! `jetfish_protocol` (re-exported from `vtty_core`); this module maps the
//! host's winit types onto it so the engine facets stay winit-free.

use winit::keyboard::{Key as WKey, ModifiersState, NamedKey as N};

use vtty::{Key, KeyLocation, KeySpec, Modifiers};

/// Maps a winit modifier state to the winit-free [`Modifiers`].
#[must_use]
#[inline]
pub(crate) fn xmod(mods: ModifiersState) -> Modifiers {
    let mut m = Modifiers::empty();
    if mods.shift_key() {
        m |= Modifiers::SHIFT;
    }
    if mods.alt_key() {
        m |= Modifiers::ALT;
    }
    if mods.control_key() {
        m |= Modifiers::CTRL;
    }
    if mods.meta_key() {
        m |= Modifiers::SUPER;
    }
    m
}

/// Maps a named winit key to its terminal [`KeySpec`] (the kitty + legacy
/// encoding table).
#[must_use]
const fn key_spec(key: &WKey) -> Option<KeySpec> {
    Some(match key {
        WKey::Named(N::Enter) => KeySpec::Fallback {
            code: 13,
            bytes: "\r",
        },
        WKey::Named(N::Tab) => KeySpec::Fallback {
            code: 9,
            bytes: "\t",
        },
        WKey::Named(N::Backspace) => KeySpec::Fallback {
            code: 127,
            bytes: "\x7f",
        },
        WKey::Named(N::Escape) => KeySpec::Fixed {
            kitty: (27, 'u'),
            bytes: "\x1b",
        },
        WKey::Named(N::ArrowUp) => KeySpec::Cursor('A'),
        WKey::Named(N::ArrowDown) => KeySpec::Cursor('B'),
        WKey::Named(N::ArrowRight) => KeySpec::Cursor('C'),
        WKey::Named(N::ArrowLeft) => KeySpec::Cursor('D'),
        WKey::Named(N::Home) => KeySpec::CsiLetter('H'),
        WKey::Named(N::End) => KeySpec::CsiLetter('F'),
        WKey::Named(N::PageUp) => KeySpec::Csi(5),
        WKey::Named(N::PageDown) => KeySpec::Csi(6),
        WKey::Named(N::Insert) => KeySpec::Csi(2),
        WKey::Named(N::Delete) => KeySpec::Csi(3),
        WKey::Named(N::F1) => KeySpec::Fixed {
            kitty: (1, 'P'),
            bytes: "\x1bOP",
        },
        WKey::Named(N::F2) => KeySpec::Fixed {
            kitty: (1, 'Q'),
            bytes: "\x1bOQ",
        },
        WKey::Named(N::F3) => KeySpec::Fixed {
            kitty: (13, '~'),
            bytes: "\x1bOR",
        },
        WKey::Named(N::F4) => KeySpec::Fixed {
            kitty: (1, 'S'),
            bytes: "\x1bOS",
        },
        WKey::Named(N::F5) => KeySpec::Csi(15),
        WKey::Named(N::F6) => KeySpec::Csi(17),
        WKey::Named(N::F7) => KeySpec::Csi(18),
        WKey::Named(N::F8) => KeySpec::Csi(19),
        WKey::Named(N::F9) => KeySpec::Csi(20),
        WKey::Named(N::F10) => KeySpec::Csi(21),
        WKey::Named(N::F11) => KeySpec::Csi(23),
        WKey::Named(N::F12) => KeySpec::Csi(24),
        WKey::Named(N::F13) => KeySpec::Pua {
            kitty: 57376,
            csi: 25,
        },
        WKey::Named(N::F14) => KeySpec::Pua {
            kitty: 57377,
            csi: 26,
        },
        WKey::Named(N::F15) => KeySpec::Pua {
            kitty: 57378,
            csi: 28,
        },
        WKey::Named(N::F16) => KeySpec::Pua {
            kitty: 57379,
            csi: 29,
        },
        WKey::Named(N::F17) => KeySpec::Pua {
            kitty: 57380,
            csi: 31,
        },
        WKey::Named(N::F18) => KeySpec::Pua {
            kitty: 57381,
            csi: 32,
        },
        WKey::Named(N::F19) => KeySpec::Pua {
            kitty: 57382,
            csi: 33,
        },
        WKey::Named(N::F20) => KeySpec::Pua {
            kitty: 57383,
            csi: 34,
        },
        WKey::Named(N::F21) => KeySpec::KittyOnly(57384),
        WKey::Named(N::F22) => KeySpec::KittyOnly(57385),
        WKey::Named(N::F23) => KeySpec::KittyOnly(57386),
        WKey::Named(N::F24) => KeySpec::KittyOnly(57387),
        WKey::Named(N::F25) => KeySpec::KittyOnly(57388),
        WKey::Named(N::F26) => KeySpec::KittyOnly(57389),
        WKey::Named(N::F27) => KeySpec::KittyOnly(57390),
        WKey::Named(N::F28) => KeySpec::KittyOnly(57391),
        WKey::Named(N::F29) => KeySpec::KittyOnly(57392),
        WKey::Named(N::F30) => KeySpec::KittyOnly(57393),
        WKey::Named(N::F31) => KeySpec::KittyOnly(57394),
        WKey::Named(N::F32) => KeySpec::KittyOnly(57395),
        WKey::Named(N::F33) => KeySpec::KittyOnly(57396),
        WKey::Named(N::F34) => KeySpec::KittyOnly(57397),
        WKey::Named(N::F35) => KeySpec::KittyOnly(57398),
        WKey::Named(N::MediaPlay) => KeySpec::KittyOnly(57428),
        WKey::Named(N::MediaPause) => KeySpec::KittyOnly(57429),
        WKey::Named(N::MediaPlayPause) => KeySpec::KittyOnly(57430),
        WKey::Named(N::MediaStop) => KeySpec::KittyOnly(57432),
        WKey::Named(N::MediaFastForward) => KeySpec::KittyOnly(57433),
        WKey::Named(N::MediaRewind) => KeySpec::KittyOnly(57434),
        WKey::Named(N::MediaTrackNext) => KeySpec::KittyOnly(57435),
        WKey::Named(N::MediaTrackPrevious) => KeySpec::KittyOnly(57436),
        WKey::Named(N::MediaRecord) => KeySpec::KittyOnly(57437),
        WKey::Named(N::AudioVolumeDown) => KeySpec::KittyOnly(57438),
        WKey::Named(N::AudioVolumeUp) => KeySpec::KittyOnly(57439),
        WKey::Named(N::AudioVolumeMute) => KeySpec::KittyOnly(57440),
        WKey::Named(N::ContextMenu) => KeySpec::LegacyOnly("\x1b[29~"),
        _ => return None,
    })
}

/// The legacy keypad mapping: `(SS3 symbol, numerical-mode char)`.
fn keypad_sym(key: &WKey) -> Option<(char, char)> {
    Some(match key {
        WKey::Character(c) => match c.as_str() {
            "0" => ('p', '0'),
            "1" => ('q', '1'),
            "2" => ('r', '2'),
            "3" => ('s', '3'),
            "4" => ('t', '4'),
            "5" => ('u', '5'),
            "6" => ('v', '6'),
            "7" => ('w', '7'),
            "8" => ('x', '8'),
            "9" => ('y', '9'),
            "." => ('n', '.'),
            "/" => ('o', '/'),
            "*" => ('j', '*'),
            "-" => ('m', '-'),
            "+" => ('k', '+'),
            "," => ('l', ','),
            "=" => ('X', '='),
            _ => return None,
        },
        WKey::Named(N::Enter) => ('M', '\r'),
        _ => return None,
    })
}

/// kitty modifier/lock keycodes, reported only under `report_all_keys`.
/// Left/Right are distinguished by [`KeyLocation`].
fn kitty_modifier_code(key: &WKey, location: KeyLocation) -> Option<u32> {
    let right = location == KeyLocation::Right;
    Some(match key {
        WKey::Named(N::Shift) => {
            if right {
                57447
            } else {
                57441
            }
        }
        WKey::Named(N::Control) => {
            if right {
                57448
            } else {
                57442
            }
        }
        WKey::Named(N::Alt) => {
            if right {
                57449
            } else {
                57443
            }
        }
        WKey::Named(N::Meta) => {
            if right {
                57450
            } else {
                57444
            }
        }
        WKey::Named(N::AltGraph) => 57453,
        WKey::Named(N::CapsLock) => 57358,
        WKey::Named(N::NumLock) => 57360,
        WKey::Named(N::ScrollLock) => 57359,
        WKey::Named(N::PrintScreen) => 57361,
        WKey::Named(N::Pause) => 57362,
        WKey::Named(N::ContextMenu) => 57363,
        _ => return None,
    })
}

/// kitty numeric-keypad keycodes (57399-57427).
fn kitty_keypad_code(key: &WKey) -> Option<u32> {
    Some(match key {
        WKey::Character(c) => match c.as_str() {
            "0" => 57399,
            "1" => 57400,
            "2" => 57401,
            "3" => 57402,
            "4" => 57403,
            "5" => 57404,
            "6" => 57405,
            "7" => 57406,
            "8" => 57407,
            "9" => 57408,
            "." => 57409,
            "/" => 57410,
            "*" => 57411,
            "-" => 57412,
            "+" => 57413,
            "=" => 57415,
            "," => 57416,
            _ => return None,
        },
        WKey::Named(N::Enter) => 57414,
        WKey::Named(N::ArrowLeft) => 57417,
        WKey::Named(N::ArrowRight) => 57418,
        WKey::Named(N::ArrowUp) => 57419,
        WKey::Named(N::ArrowDown) => 57420,
        WKey::Named(N::PageUp) => 57421,
        WKey::Named(N::PageDown) => 57422,
        WKey::Named(N::Home) => 57423,
        WKey::Named(N::End) => 57424,
        WKey::Named(N::Insert) => 57425,
        WKey::Named(N::Delete) => 57426,
        _ => return None,
    })
}

/// Maps a winit key + location to the winit-free [`Key`] model.
#[must_use]
fn key_model(key: &WKey, location: KeyLocation) -> Option<Key> {
    if location == KeyLocation::Numpad
        && let Some(kitty) = kitty_keypad_code(key)
    {
        return Some(Key::Keypad {
            kitty,
            legacy: keypad_sym(key),
            spec: key_spec(key),
        });
    }
    match key {
        WKey::Character(c) => Some(Key::Character(c.chars().next()?)),
        WKey::Named(N::Backspace) => Some(Key::Backspace),
        WKey::Named(N::Tab) => Some(Key::Tab),
        WKey::Named(_) => {
            if let Some(code) = kitty_modifier_code(key, location) {
                let legacy = match key_spec(key) {
                    Some(KeySpec::LegacyOnly(bytes)) => Some(bytes),
                    _ => None,
                };
                Some(Key::Modifier {
                    kitty: code,
                    legacy,
                })
            } else {
                key_spec(key).map(Key::Named)
            }
        }
        _ => None,
    }
}

/// Converts a winit key location to the winit-free [`KeyLocation`].
#[must_use]
#[inline]
pub(crate) const fn key_location(location: winit::keyboard::KeyLocation) -> KeyLocation {
    match location {
        winit::keyboard::KeyLocation::Standard => KeyLocation::Standard,
        winit::keyboard::KeyLocation::Left => KeyLocation::Left,
        winit::keyboard::KeyLocation::Right => KeyLocation::Right,
        winit::keyboard::KeyLocation::Numpad => KeyLocation::Numpad,
    }
}

/// Converts a winit key event into the protocol key + modifiers the engine
/// facets accept, or `None` when the key has no terminal encoding.
#[must_use]
pub(crate) fn winit_key(
    key: &WKey,
    mods: ModifiersState,
    location: winit::keyboard::KeyLocation,
) -> Option<(Key, Modifiers)> {
    Some((key_model(key, key_location(location))?, xmod(mods)))
}

#[cfg(test)]
#[path = "../tests/keyboard/mod.rs"]
mod tests;
