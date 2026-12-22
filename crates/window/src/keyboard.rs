// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! winit key to protocol key model adapter. The winit-free key model lives in
//! `jetfish_protocol`, re-exported from `vtty_core`.

use vtty::{Key, KeyLocation, KeySpec, Modifiers};
use winit::keyboard::{Key as WKey, ModifiersState, NamedKey as N};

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

/// Maps a named winit key to its terminal [`KeySpec`], the kitty + legacy
/// encoding table.
#[must_use]
const fn key_spec(key: &WKey) -> Option<KeySpec> {
    Some(match key {
        WKey::Named(N::Enter) => KeySpec::Fallback { code: 13, bytes: "\r" },
        WKey::Named(N::Tab) => KeySpec::Fallback { code: 9, bytes: "\t" },
        WKey::Named(N::Backspace) => KeySpec::Fallback { code: 127, bytes: "\x7f" },
        WKey::Named(N::Escape) => KeySpec::Fixed { kitty: (27, 'u'), bytes: "\x1b" },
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
        WKey::Named(N::F1) => KeySpec::Fixed { kitty: (1, 'P'), bytes: "\x1bOP" },
        WKey::Named(N::F2) => KeySpec::Fixed { kitty: (1, 'Q'), bytes: "\x1bOQ" },
        WKey::Named(N::F3) => KeySpec::Fixed { kitty: (13, '~'), bytes: "\x1bOR" },
        WKey::Named(N::F4) => KeySpec::Fixed { kitty: (1, 'S'), bytes: "\x1bOS" },
        WKey::Named(N::F5) => KeySpec::Csi(15),
        WKey::Named(N::F6) => KeySpec::Csi(17),
        WKey::Named(N::F7) => KeySpec::Csi(18),
        WKey::Named(N::F8) => KeySpec::Csi(19),
        WKey::Named(N::F9) => KeySpec::Csi(20),
        WKey::Named(N::F10) => KeySpec::Csi(21),
        WKey::Named(N::F11) => KeySpec::Csi(23),
        WKey::Named(N::F12) => KeySpec::Csi(24),
        WKey::Named(N::F13) => KeySpec::Pua { kitty: 57376, csi: 25 },
        WKey::Named(N::F14) => KeySpec::Pua { kitty: 57377, csi: 26 },
        WKey::Named(N::F15) => KeySpec::Pua { kitty: 57378, csi: 28 },
        WKey::Named(N::F16) => KeySpec::Pua { kitty: 57379, csi: 29 },
        WKey::Named(N::F17) => KeySpec::Pua { kitty: 57380, csi: 31 },
        WKey::Named(N::F18) => KeySpec::Pua { kitty: 57381, csi: 32 },
        WKey::Named(N::F19) => KeySpec::Pua { kitty: 57382, csi: 33 },
        WKey::Named(N::F20) => KeySpec::Pua { kitty: 57383, csi: 34 },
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

/// Returns the legacy keypad mapping, `(SS3 symbol, numerical-mode char)`.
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

/// Returns the kitty modifier/lock keycode, reported only under
/// `report_all_keys`. Left/Right are distinguished by [`KeyLocation`].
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

/// Returns the kitty numeric-keypad keycode, 57399-57427.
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
        return Some(Key::Keypad { kitty, legacy: keypad_sym(key), spec: key_spec(key) });
    }
    match key {
        WKey::Character(c) => Some(Key::Character(c.chars().next()?)),
        WKey::Named(N::Backspace) => Some(Key::Backspace),
        WKey::Named(N::Tab) => Some(Key::Tab),
        WKey::Named(_) => {
            let spec = key_spec(key);
            if let Some(code) = kitty_modifier_code(key, location) {
                let legacy = match spec {
                    Some(KeySpec::LegacyOnly(bytes)) => Some(bytes),
                    _ => None,
                };
                Some(Key::Modifier { kitty: code, legacy })
            } else {
                spec.map(Key::Named)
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

/// Converts a winit key event into the protocol key and modifiers, or `None`
/// when the key has no terminal encoding.
#[must_use]
pub(crate) fn winit_key(
    key: &WKey,
    mods: ModifiersState,
    location: winit::keyboard::KeyLocation,
) -> Option<(Key, Modifiers)> {
    Some((key_model(key, key_location(location))?, xmod(mods)))
}

#[cfg(test)]
mod tests {
    use compact_str::CompactString;
    use vtty::{
        KeyEncoding, KeyEventKind, KeyLocation, KeyModes, KittyFlags, encode_key, legacy_ctrl,
    };
    use winit::keyboard::{Key, ModifiersState, NamedKey};

    use super::{key_model, xmod};

    fn encode_key_event_full(
        key: &Key,
        mods: ModifiersState,
        encoding: KeyEncoding,
        kind: KeyEventKind,
        text: Option<&str>,
        location: KeyLocation,
        modes: KeyModes,
    ) -> Option<CompactString> {
        let k = key_model(key, location)?;
        encode_key(&k, xmod(mods), encoding, kind, modes, text)
    }

    fn encode_key_event_with_text(
        key: &Key,
        mods: ModifiersState,
        encoding: KeyEncoding,
        kind: KeyEventKind,
        text: Option<&str>,
    ) -> Option<CompactString> {
        encode_key_event_full(
            key,
            mods,
            encoding,
            kind,
            text,
            KeyLocation::Standard,
            KeyModes::default(),
        )
    }

    fn encode_key_event(
        key: &Key,
        mods: ModifiersState,
        encoding: KeyEncoding,
        kind: KeyEventKind,
    ) -> Option<CompactString> {
        encode_key_event_with_text(key, mods, encoding, kind, None)
    }

    fn esc() -> Key {
        Key::Named(NamedKey::Escape)
    }

    fn h() -> Key {
        Key::Character("h".into())
    }

    fn keypad(c: &str) -> Key {
        Key::Character(c.into())
    }

    fn enc(key: &Key, mods: ModifiersState, encoding: KeyEncoding) -> Option<CompactString> {
        encode_key_event(key, mods, encoding, KeyEventKind::Press)
    }

    fn named(n: NamedKey) -> Key {
        Key::Named(n)
    }

    #[test]
    fn kitty_disambiguate_encodes_esc_as_csi_27_u() {
        let flags = KittyFlags::DISAMBIGUATE.bits();
        let b = encode_key_event(
            &esc(),
            ModifiersState::empty(),
            KeyEncoding::Kitty(flags),
            KeyEventKind::Press,
        )
        .unwrap();
        assert_eq!(b, "\x1b[27u");
    }

    #[test]
    fn legacy_encodes_esc_as_raw_0x1b() {
        let b = encode_key_event(
            &esc(),
            ModifiersState::empty(),
            KeyEncoding::Legacy,
            KeyEventKind::Press,
        )
        .unwrap();
        assert_eq!(b, "\x1b");
    }

    #[test]
    fn legacy_keypad_application_ss3() {
        let modes = KeyModes { application_keypad: true, ..Default::default() };
        let b = encode_key_event_full(
            &keypad("1"),
            ModifiersState::empty(),
            KeyEncoding::Legacy,
            KeyEventKind::Press,
            None,
            KeyLocation::Numpad,
            modes,
        )
        .unwrap();
        assert_eq!(b, "\x1bOq");
        // The main-row `1` is unaffected by the keypad mode.
        let b = encode_key_event_full(
            &keypad("1"),
            ModifiersState::empty(),
            KeyEncoding::Legacy,
            KeyEventKind::Press,
            None,
            KeyLocation::Standard,
            modes,
        )
        .unwrap();
        assert_eq!(b, "1");
    }

    #[test]
    fn legacy_keypad_numerical_plain() {
        let b = encode_key_event_full(
            &keypad("1"),
            ModifiersState::empty(),
            KeyEncoding::Legacy,
            KeyEventKind::Press,
            None,
            KeyLocation::Numpad,
            KeyModes::default(),
        )
        .unwrap();
        assert_eq!(b, "1");
    }

    #[test]
    fn legacy_keypad_numlock_ignored() {
        let modes =
            KeyModes { application_keypad: true, numlock_ignored: true, ..Default::default() };
        let b = encode_key_event_full(
            &keypad("1"),
            ModifiersState::empty(),
            KeyEncoding::Legacy,
            KeyEventKind::Press,
            None,
            KeyLocation::Numpad,
            modes,
        )
        .unwrap();
        assert_eq!(b, "1");
    }

    #[test]
    fn legacy_keypad_enter_ss3() {
        let modes = KeyModes { application_keypad: true, ..Default::default() };
        let b = encode_key_event_full(
            &Key::Named(NamedKey::Enter),
            ModifiersState::empty(),
            KeyEncoding::Legacy,
            KeyEventKind::Press,
            None,
            KeyLocation::Numpad,
            modes,
        )
        .unwrap();
        assert_eq!(b, "\x1bOM");
    }

    #[test]
    fn legacy_backarrow_backspace() {
        let modes = KeyModes { backarrow: true, ..Default::default() };
        let b = encode_key_event_full(
            &Key::Named(NamedKey::Backspace),
            ModifiersState::empty(),
            KeyEncoding::Legacy,
            KeyEventKind::Press,
            None,
            KeyLocation::Standard,
            modes,
        )
        .unwrap();
        assert_eq!(b, "\x08");
    }

    #[test]
    fn kitty_keypad_keycode() {
        let b = encode_key_event_full(
            &keypad("1"),
            ModifiersState::empty(),
            KeyEncoding::Kitty(KittyFlags::DISAMBIGUATE.bits()),
            KeyEventKind::Press,
            None,
            KeyLocation::Numpad,
            KeyModes::default(),
        )
        .unwrap();
        assert_eq!(b, "\x1b[57400u");
    }

    #[test]
    fn kitty_modifier_left_right() {
        let flags = KittyFlags::DISAMBIGUATE.bits() | KittyFlags::REPORT_ALL_KEYS.bits();
        let shift = Key::Named(NamedKey::Shift);
        let left = encode_key_event_full(
            &shift,
            ModifiersState::empty(),
            KeyEncoding::Kitty(flags),
            KeyEventKind::Press,
            None,
            KeyLocation::Left,
            KeyModes::default(),
        )
        .unwrap();
        assert_eq!(left, "\x1b[57441u");
        let right = encode_key_event_full(
            &shift,
            ModifiersState::empty(),
            KeyEncoding::Kitty(flags),
            KeyEventKind::Press,
            None,
            KeyLocation::Right,
            KeyModes::default(),
        )
        .unwrap();
        assert_eq!(right, "\x1b[57447u");
    }

    #[test]
    fn legacy_function_keys() {
        let f = |n: NamedKey| {
            encode_key_event(
                &Key::Named(n),
                ModifiersState::empty(),
                KeyEncoding::Legacy,
                KeyEventKind::Press,
            )
            .unwrap()
        };
        assert_eq!(f(NamedKey::F1), "\x1bOP");
        assert_eq!(f(NamedKey::F5), "\x1b[15~");
        assert_eq!(f(NamedKey::F12), "\x1b[24~");
        assert_eq!(f(NamedKey::F13), "\x1b[25~");
        assert_eq!(f(NamedKey::ContextMenu), "\x1b[29~");
    }

    #[test]
    fn legacy_shift_tab_backtab() {
        let b = encode_key_event_full(
            &Key::Named(NamedKey::Tab),
            ModifiersState::SHIFT,
            KeyEncoding::Legacy,
            KeyEventKind::Press,
            None,
            KeyLocation::Standard,
            KeyModes::default(),
        )
        .unwrap();
        assert_eq!(b, "\x1b[Z");
    }

    #[test]
    fn legacy_ctrl_digits_and_csi_u_fallback() {
        let ctrl = |c: &str| {
            encode_key_event_full(
                &keypad(c),
                ModifiersState::CONTROL,
                KeyEncoding::Legacy,
                KeyEventKind::Press,
                None,
                KeyLocation::Standard,
                KeyModes::default(),
            )
            .unwrap()
        };
        assert_eq!(ctrl("2"), "\x00");
        assert_eq!(ctrl("3"), "\x1b");
        assert_eq!(ctrl("["), "\x1b");
        assert_eq!(ctrl("0"), "0");
        assert_eq!(ctrl("/"), "\x1f");
        let b = encode_key_event_full(
            &keypad("?"),
            ModifiersState::CONTROL | ModifiersState::SHIFT,
            KeyEncoding::Legacy,
            KeyEventKind::Press,
            None,
            KeyLocation::Standard,
            KeyModes::default(),
        )
        .unwrap();
        assert_eq!(b, "\x1b[63;6u");
        assert_eq!(ctrl("+"), "\x1b[43;5u");
    }

    #[test]
    fn kitty_drops_release_without_report_events() {
        let flags = KittyFlags::DISAMBIGUATE.bits();
        assert_eq!(
            encode_key_event_with_text(
                &h(),
                ModifiersState::empty(),
                KeyEncoding::Kitty(flags),
                KeyEventKind::Release,
                Some("h"),
            ),
            None
        );
    }

    #[test]
    fn kitty_herdr_flags_encode_single_space_and_backspace() {
        let flags = KittyFlags::DISAMBIGUATE.bits() | KittyFlags::REPORT_ALTERNATE_KEYS.bits();
        let space = Key::Character(" ".into());
        let press = encode_key_event_with_text(
            &space,
            ModifiersState::empty(),
            KeyEncoding::Kitty(flags),
            KeyEventKind::Press,
            Some(" "),
        )
        .unwrap();
        assert_eq!(press, " ");
        assert_eq!(
            encode_key_event_with_text(
                &space,
                ModifiersState::empty(),
                KeyEncoding::Kitty(flags),
                KeyEventKind::Release,
                None,
            ),
            None
        );

        let bs = Key::Named(NamedKey::Backspace);
        let press = encode_key_event_with_text(
            &bs,
            ModifiersState::empty(),
            KeyEncoding::Kitty(flags),
            KeyEventKind::Press,
            Some("\u{8}"),
        )
        .unwrap();
        assert_eq!(press, "\x7f");
        assert_eq!(
            encode_key_event_with_text(
                &bs,
                ModifiersState::empty(),
                KeyEncoding::Kitty(flags),
                KeyEventKind::Release,
                None,
            ),
            None
        );
    }

    #[test]
    fn kitty_report_events_distinguishes_release() {
        let flags = KittyFlags::DISAMBIGUATE.bits() | KittyFlags::REPORT_EVENT_TYPES.bits();
        let press = encode_key_event_with_text(
            &h(),
            ModifiersState::empty(),
            KeyEncoding::Kitty(flags),
            KeyEventKind::Press,
            Some("h"),
        )
        .unwrap();
        assert_eq!(press, "h");

        let release = encode_key_event_with_text(
            &h(),
            ModifiersState::empty(),
            KeyEncoding::Kitty(flags),
            KeyEventKind::Release,
            Some("h"),
        )
        .unwrap();
        assert_eq!(release, "\x1b[104;1:3u");
    }

    #[test]
    fn kitty_report_events_releases_named_keys_as_events() {
        let flags = KittyFlags::DISAMBIGUATE.bits()
            | KittyFlags::REPORT_EVENT_TYPES.bits()
            | KittyFlags::REPORT_ALTERNATE_KEYS.bits();
        let release = |key: &Key, text: Option<&str>| {
            encode_key_event_with_text(
                key,
                ModifiersState::empty(),
                KeyEncoding::Kitty(flags),
                KeyEventKind::Release,
                text,
            )
            .unwrap()
        };
        assert_eq!(release(&Key::Character(" ".into()), None), "\x1b[32;1:3u");
        assert_eq!(release(&Key::Named(NamedKey::Backspace), None), "\x1b[127;1:3u");
        assert_eq!(release(&Key::Named(NamedKey::Enter), None), "\x1b[13;1:3u");
        assert_eq!(release(&Key::Named(NamedKey::Tab), None), "\x1b[9;1:3u");
    }

    #[test]
    fn ctrl_letter_with_control_char_text_stays_raw() {
        let b = encode_key_event_with_text(
            &Key::Character("c".into()),
            ModifiersState::CONTROL,
            KeyEncoding::Legacy,
            KeyEventKind::Press,
            Some("\x03"),
        )
        .unwrap();
        assert_eq!(b, "\x03");
    }

    #[test]
    fn keyboard_legacy_ctrl_letters() {
        assert_eq!(
            enc(&Key::Character("b".into()), ModifiersState::CONTROL, KeyEncoding::Legacy),
            Some("\x02".into())
        );
        assert_eq!(
            enc(&Key::Character("z".into()), ModifiersState::CONTROL, KeyEncoding::Legacy),
            Some("\x1a".into())
        );
        assert_eq!(
            enc(&Key::Character("e".into()), ModifiersState::CONTROL, KeyEncoding::Legacy),
            Some("\x05".into())
        );
    }

    #[test]
    fn keyboard_legacy_ctrl_i_and_m_map_to_ht_and_cr() {
        assert_eq!(
            enc(&Key::Character("i".into()), ModifiersState::CONTROL, KeyEncoding::Legacy),
            Some("\x09".into())
        );
        assert_eq!(
            enc(&Key::Character("m".into()), ModifiersState::CONTROL, KeyEncoding::Legacy),
            Some("\x0d".into())
        );
    }

    #[test]
    fn legacy_ctrl_matches_vt100_table_3_5() {
        for (byte, want) in [
            (b' ', 0x00_u8),
            (b'i', 0x09),
            (b'm', 0x0d),
            (b'z', 0x1a),
            (b'[', 0x1b),
            (b'\\', 0x1c),
            (b']', 0x1d),
            (b'~', 0x1e),
            (b'?', 0x1f),
        ] {
            assert_eq!(legacy_ctrl(byte), Some(want as char));
        }
    }

    #[test]
    fn keyboard_legacy_controls() {
        assert_eq!(
            enc(&named(NamedKey::Enter), ModifiersState::empty(), KeyEncoding::Legacy),
            Some("\r".into())
        );
        assert_eq!(
            enc(&named(NamedKey::Tab), ModifiersState::empty(), KeyEncoding::Legacy),
            Some("\t".into())
        );
        assert_eq!(
            enc(&named(NamedKey::Backspace), ModifiersState::empty(), KeyEncoding::Legacy),
            Some("\x7f".into())
        );
        assert_eq!(
            enc(&named(NamedKey::Backspace), ModifiersState::ALT, KeyEncoding::Legacy),
            Some("\x1b\x7f".into())
        );
    }

    #[test]
    fn keyboard_legacy_arrows_and_home() {
        assert_eq!(
            enc(&named(NamedKey::ArrowUp), ModifiersState::empty(), KeyEncoding::Legacy),
            Some("\x1b[A".into())
        );
        assert_eq!(
            enc(&named(NamedKey::ArrowLeft), ModifiersState::CONTROL, KeyEncoding::Legacy),
            Some("\x1b[1;5D".into())
        );
        assert_eq!(
            enc(&named(NamedKey::ArrowRight), ModifiersState::CONTROL, KeyEncoding::Legacy),
            Some("\x1b[1;5C".into())
        );
        assert_eq!(
            enc(&named(NamedKey::Home), ModifiersState::empty(), KeyEncoding::Legacy),
            Some("\x1b[H".into())
        );
        assert_eq!(
            enc(
                &named(NamedKey::ArrowUp),
                ModifiersState::empty(),
                KeyEncoding::ApplicationCursorKeys
            ),
            Some("\x1bOA".into())
        );
        assert_eq!(
            enc(
                &named(NamedKey::ArrowLeft),
                ModifiersState::empty(),
                KeyEncoding::ApplicationCursorKeys
            ),
            Some("\x1bOD".into())
        );
    }

    #[test]
    fn legacy_shift_alt_arrows_use_modify_other_keys() {
        assert_eq!(
            enc(&named(NamedKey::ArrowUp), ModifiersState::SHIFT, KeyEncoding::Legacy),
            Some("\x1b[1;2A".into())
        );
        assert_eq!(
            enc(&named(NamedKey::ArrowDown), ModifiersState::SHIFT, KeyEncoding::Legacy),
            Some("\x1b[1;2B".into())
        );
        assert_eq!(
            enc(&named(NamedKey::ArrowLeft), ModifiersState::SHIFT, KeyEncoding::Legacy),
            Some("\x1b[1;2D".into())
        );
        assert_eq!(
            enc(&named(NamedKey::ArrowUp), ModifiersState::ALT, KeyEncoding::Legacy),
            Some("\x1b[1;3A".into())
        );
        assert_eq!(
            enc(&named(NamedKey::ArrowDown), ModifiersState::ALT, KeyEncoding::Legacy),
            Some("\x1b[1;3B".into())
        );
        assert_eq!(
            enc(
                &named(NamedKey::ArrowUp),
                ModifiersState::SHIFT,
                KeyEncoding::ApplicationCursorKeys
            ),
            Some("\x1b[1;2A".into())
        );
        assert_eq!(
            enc(&named(NamedKey::ArrowUp), ModifiersState::ALT, KeyEncoding::ApplicationCursorKeys),
            Some("\x1b[1;3A".into())
        );
    }

    #[test]
    fn kitty_arrows_encode_csi_and_drop_release() {
        let flags = KittyFlags::DISAMBIGUATE.bits() | KittyFlags::REPORT_ALTERNATE_KEYS.bits();
        let left = named(NamedKey::ArrowLeft);
        let press = encode_key_event_with_text(
            &left,
            ModifiersState::empty(),
            KeyEncoding::Kitty(flags),
            KeyEventKind::Press,
            None,
        )
        .unwrap();
        assert_eq!(press, "\x1b[D");
        assert_eq!(
            encode_key_event_with_text(
                &left,
                ModifiersState::empty(),
                KeyEncoding::Kitty(flags),
                KeyEventKind::Release,
                None,
            ),
            None
        );

        let right = named(NamedKey::ArrowRight);
        let press = encode_key_event_with_text(
            &right,
            ModifiersState::empty(),
            KeyEncoding::Kitty(flags),
            KeyEventKind::Press,
            None,
        )
        .unwrap();
        assert_eq!(press, "\x1b[C");
    }

    #[test]
    fn keyboard_legacy_editing_keys() {
        assert_eq!(
            enc(&named(NamedKey::End), ModifiersState::empty(), KeyEncoding::Legacy),
            Some("\x1b[F".into())
        );
        assert_eq!(
            enc(&named(NamedKey::PageUp), ModifiersState::empty(), KeyEncoding::Legacy),
            Some("\x1b[5~".into())
        );
        assert_eq!(
            enc(&named(NamedKey::PageDown), ModifiersState::empty(), KeyEncoding::Legacy),
            Some("\x1b[6~".into())
        );
        assert_eq!(
            enc(&named(NamedKey::Delete), ModifiersState::empty(), KeyEncoding::Legacy),
            Some("\x1b[3~".into())
        );
        assert_eq!(
            enc(&named(NamedKey::Insert), ModifiersState::empty(), KeyEncoding::Legacy),
            Some("\x1b[2~".into())
        );
    }

    #[test]
    fn keyboard_xterm_modify_other_keys() {
        assert_eq!(
            enc(&named(NamedKey::ArrowUp), ModifiersState::ALT, KeyEncoding::ModifyOtherKeys(1)),
            Some("\x1b[1;3A".into())
        );
        assert_eq!(
            enc(
                &named(NamedKey::ArrowLeft),
                ModifiersState::CONTROL,
                KeyEncoding::ModifyOtherKeys(1)
            ),
            Some("\x1b[1;5D".into())
        );
        assert_eq!(
            enc(&named(NamedKey::PageUp), ModifiersState::SHIFT, KeyEncoding::ModifyOtherKeys(1)),
            Some("\x1b[5;2~".into())
        );
    }

    #[test]
    fn keyboard_kitty_protocol() {
        let k = KeyEncoding::Kitty(1);
        assert_eq!(
            enc(&named(NamedKey::Backspace), ModifiersState::ALT, k),
            Some("\x1b[127;3u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::ArrowUp), ModifiersState::CONTROL, k),
            Some("\x1b[1;5A".into())
        );
        assert_eq!(
            enc(&Key::Character("a".into()), ModifiersState::CONTROL, k),
            Some("\x1b[97;5u".into())
        );
        assert_eq!(enc(&Key::Character("a".into()), ModifiersState::empty(), k), Some("a".into()));
        assert_eq!(
            enc(&named(NamedKey::ArrowUp), ModifiersState::empty(), k),
            Some("\x1b[A".into())
        );
        assert_eq!(
            enc(&named(NamedKey::PageUp), ModifiersState::empty(), k),
            Some("\x1b[5~".into())
        );
        assert_eq!(enc(&named(NamedKey::Enter), ModifiersState::empty(), k), Some("\r".into()));
        assert_eq!(
            enc(&named(NamedKey::Enter), ModifiersState::CONTROL, k),
            Some("\x1b[13;5u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::ArrowLeft), ModifiersState::SHIFT, k),
            Some("\x1b[1;2D".into())
        );
    }

    #[test]
    fn kitty_disambiguate_keeps_plain_shift_as_text() {
        let shift_text = |base: &str, shifted: &str, flags: u8| {
            encode_key_event_full(
                &Key::Character(base.into()),
                ModifiersState::SHIFT,
                KeyEncoding::Kitty(flags),
                KeyEventKind::Press,
                Some(shifted),
                KeyLocation::Standard,
                KeyModes::default(),
            )
        };
        assert_eq!(shift_text("a", "A", 1), Some("A".into()));
        assert_eq!(shift_text(";", ":", 1), Some(":".into()));
        assert_eq!(shift_text("1", "!", 1), Some("!".into()));
        assert_eq!(shift_text("a", "A", 1 | 8), Some("\x1b[97;2u".into()));
        assert_eq!(shift_text(";", ":", 1 | 8), Some("\x1b[59;2u".into()));
    }

    #[test]
    fn keyboard_kitty_report_alternates() {
        let k = KeyEncoding::Kitty(5);
        assert_eq!(
            enc(&Key::Character("a".into()), ModifiersState::CONTROL, k),
            Some("\x1b[97::97;5u".into())
        );
        assert_eq!(enc(&Key::Character("a".into()), ModifiersState::SHIFT, k), Some("A".into()));
        assert_eq!(
            enc(&Key::Character("a".into()), ModifiersState::CONTROL | ModifiersState::SHIFT, k,),
            Some("\x1b[97:65:97;6u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::ArrowUp), ModifiersState::CONTROL, k),
            Some("\x1b[1;5A".into())
        );
    }

    #[test]
    fn shift_minus_underscore_uses_text_and_unshifted_base() {
        let cases: [(&str, &str); 20] = [
            ("1", "!"),
            ("2", "@"),
            ("3", "#"),
            ("4", "$"),
            ("5", "%"),
            ("6", "^"),
            ("7", "&"),
            ("8", "*"),
            ("9", "("),
            ("0", ")"),
            ("-", "_"),
            ("=", "+"),
            ("[", "{"),
            ("]", "}"),
            ("\\", "|"),
            (";", ":"),
            ("'", "\""),
            (",", "<"),
            (".", ">"),
            ("/", "?"),
        ];
        for (base, shifted) in cases {
            assert_eq!(
                encode_key_event_full(
                    &Key::Character(base.into()),
                    ModifiersState::SHIFT,
                    KeyEncoding::Legacy,
                    KeyEventKind::Press,
                    Some(shifted),
                    KeyLocation::Standard,
                    KeyModes::default(),
                ),
                Some(shifted.into()),
                "legacy {base}+SHIFT"
            );
            assert_eq!(
                encode_key_event_full(
                    &Key::Character(base.into()),
                    ModifiersState::SHIFT,
                    KeyEncoding::Kitty(5),
                    KeyEventKind::Press,
                    Some(shifted),
                    KeyLocation::Standard,
                    KeyModes::default(),
                ),
                Some(shifted.into()),
                "kitty {base}+SHIFT"
            );
        }
        assert_eq!(
            encode_key_event_full(
                &Key::Character("1".into()),
                ModifiersState::SHIFT,
                KeyEncoding::ModifyOtherKeys(1),
                KeyEventKind::Press,
                Some("!"),
                KeyLocation::Standard,
                KeyModes::default(),
            ),
            Some("!".into())
        );
    }

    #[test]
    fn keyboard_kitty_report_events() {
        let k = KeyEncoding::Kitty(3);
        let ev = |key: &Key, mods: ModifiersState, kind: KeyEventKind| {
            encode_key_event(key, mods, k, kind)
        };
        assert_eq!(
            ev(&Key::Character("a".into()), ModifiersState::CONTROL, KeyEventKind::Release),
            Some("\x1b[97;5:3u".into())
        );
        assert_eq!(
            ev(&named(NamedKey::ArrowUp), ModifiersState::empty(), KeyEventKind::Release),
            Some("\x1b[1;1:3A".into())
        );
        assert_eq!(
            ev(&named(NamedKey::ArrowLeft), ModifiersState::CONTROL, KeyEventKind::Repeat),
            Some("\x1b[1;5:2D".into())
        );
        assert_eq!(
            encode_key_event(
                &Key::Character("a".into()),
                ModifiersState::empty(),
                KeyEncoding::Legacy,
                KeyEventKind::Release
            ),
            None
        );
    }

    #[test]
    fn keyboard_kitty_report_all_keys() {
        let k = KeyEncoding::Kitty(9);
        assert_eq!(
            enc(&Key::Character("a".into()), ModifiersState::empty(), k),
            Some("\x1b[97u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::Shift), ModifiersState::SHIFT, k),
            Some("\x1b[57441;2u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::Control), ModifiersState::CONTROL, k),
            Some("\x1b[57442;5u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::PrintScreen), ModifiersState::empty(), k),
            Some("\x1b[57361u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::Pause), ModifiersState::empty(), k),
            Some("\x1b[57362u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::ContextMenu), ModifiersState::empty(), k),
            Some("\x1b[57363u".into())
        );
    }

    #[test]
    fn keyboard_kitty_report_all_legacy_fallback_keys() {
        let all = KeyEncoding::Kitty(9);
        assert_eq!(
            enc(&named(NamedKey::Tab), ModifiersState::empty(), all),
            Some("\x1b[9u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::Enter), ModifiersState::empty(), all),
            Some("\x1b[13u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::Backspace), ModifiersState::empty(), all),
            Some("\x1b[127u".into())
        );
        let dis = KeyEncoding::Kitty(1);
        assert_eq!(enc(&named(NamedKey::Tab), ModifiersState::empty(), dis), Some("\t".into()));
        assert_eq!(enc(&named(NamedKey::Enter), ModifiersState::empty(), dis), Some("\r".into()));
    }

    #[test]
    fn keyboard_kitty_f13_and_media_pua_codes() {
        let k = KeyEncoding::Kitty(1);
        assert_eq!(
            enc(&named(NamedKey::F13), ModifiersState::empty(), k),
            Some("\x1b[57376u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::F24), ModifiersState::empty(), k),
            Some("\x1b[57387u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::F35), ModifiersState::empty(), k),
            Some("\x1b[57398u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::MediaPlay), ModifiersState::empty(), k),
            Some("\x1b[57428u".into())
        );
        assert_eq!(
            enc(&named(NamedKey::AudioVolumeMute), ModifiersState::empty(), k),
            Some("\x1b[57440u".into())
        );
    }

    #[test]
    fn keyboard_kitty_report_text() {
        let k = KeyEncoding::Kitty(25);
        assert_eq!(
            encode_key_event_with_text(
                &Key::Character("a".into()),
                ModifiersState::SHIFT,
                k,
                KeyEventKind::Press,
                Some("A"),
            ),
            Some("\x1b[97;2;65u".into())
        );
        assert_eq!(
            encode_key_event_with_text(
                &Key::Character("a".into()),
                ModifiersState::empty(),
                k,
                KeyEventKind::Press,
                Some("a"),
            ),
            Some("\x1b[97;;97u".into())
        );
    }

    #[test]
    fn keyboard_xterm_modify_other_keys_mode2() {
        assert_eq!(
            enc(
                &Key::Character("a".into()),
                ModifiersState::CONTROL,
                KeyEncoding::ModifyOtherKeys(2)
            ),
            Some("\x1b[27;5;97~".into())
        );
        assert_eq!(
            enc(&named(NamedKey::Enter), ModifiersState::ALT, KeyEncoding::ModifyOtherKeys(2)),
            Some("\x1b[27;3;13~".into())
        );
        assert_eq!(
            enc(
                &named(NamedKey::Backspace),
                ModifiersState::CONTROL,
                KeyEncoding::ModifyOtherKeys(2)
            ),
            Some("\x1b[27;5;8~".into())
        );
    }
}
