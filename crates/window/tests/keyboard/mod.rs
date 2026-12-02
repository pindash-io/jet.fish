// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use compact_str::CompactString;
use winit::keyboard::{Key, ModifiersState, NamedKey};

use vtty::{KeyEncoding, KeyEventKind, KeyLocation, KeyModes, KittyFlags, encode_key, legacy_ctrl};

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
    let modes = KeyModes {
        application_keypad: true,
        ..Default::default()
    };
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
    let modes = KeyModes {
        application_keypad: true,
        numlock_ignored: true,
        ..Default::default()
    };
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
    let modes = KeyModes {
        application_keypad: true,
        ..Default::default()
    };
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
    let modes = KeyModes {
        backarrow: true,
        ..Default::default()
    };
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
    assert_eq!(
        release(&Key::Named(NamedKey::Backspace), None),
        "\x1b[127;1:3u"
    );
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
        enc(
            &Key::Character("b".into()),
            ModifiersState::CONTROL,
            KeyEncoding::Legacy
        ),
        Some("\x02".into())
    );
    assert_eq!(
        enc(
            &Key::Character("z".into()),
            ModifiersState::CONTROL,
            KeyEncoding::Legacy
        ),
        Some("\x1a".into())
    );
    assert_eq!(
        enc(
            &Key::Character("e".into()),
            ModifiersState::CONTROL,
            KeyEncoding::Legacy
        ),
        Some("\x05".into())
    );
}

#[test]
fn keyboard_legacy_ctrl_i_and_m_map_to_ht_and_cr() {
    assert_eq!(
        enc(
            &Key::Character("i".into()),
            ModifiersState::CONTROL,
            KeyEncoding::Legacy
        ),
        Some("\x09".into())
    );
    assert_eq!(
        enc(
            &Key::Character("m".into()),
            ModifiersState::CONTROL,
            KeyEncoding::Legacy
        ),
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
        enc(
            &named(NamedKey::Enter),
            ModifiersState::empty(),
            KeyEncoding::Legacy
        ),
        Some("\r".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::Tab),
            ModifiersState::empty(),
            KeyEncoding::Legacy
        ),
        Some("\t".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::Backspace),
            ModifiersState::empty(),
            KeyEncoding::Legacy
        ),
        Some("\x7f".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::Backspace),
            ModifiersState::ALT,
            KeyEncoding::Legacy
        ),
        Some("\x1b\x7f".into())
    );
}

#[test]
fn keyboard_legacy_arrows_and_home() {
    assert_eq!(
        enc(
            &named(NamedKey::ArrowUp),
            ModifiersState::empty(),
            KeyEncoding::Legacy
        ),
        Some("\x1b[A".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::ArrowLeft),
            ModifiersState::CONTROL,
            KeyEncoding::Legacy
        ),
        Some("\x1b[1;5D".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::ArrowRight),
            ModifiersState::CONTROL,
            KeyEncoding::Legacy
        ),
        Some("\x1b[1;5C".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::Home),
            ModifiersState::empty(),
            KeyEncoding::Legacy
        ),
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
        enc(
            &named(NamedKey::ArrowUp),
            ModifiersState::SHIFT,
            KeyEncoding::Legacy
        ),
        Some("\x1b[1;2A".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::ArrowDown),
            ModifiersState::SHIFT,
            KeyEncoding::Legacy
        ),
        Some("\x1b[1;2B".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::ArrowLeft),
            ModifiersState::SHIFT,
            KeyEncoding::Legacy
        ),
        Some("\x1b[1;2D".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::ArrowUp),
            ModifiersState::ALT,
            KeyEncoding::Legacy
        ),
        Some("\x1b[1;3A".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::ArrowDown),
            ModifiersState::ALT,
            KeyEncoding::Legacy
        ),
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
        enc(
            &named(NamedKey::ArrowUp),
            ModifiersState::ALT,
            KeyEncoding::ApplicationCursorKeys
        ),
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
        enc(
            &named(NamedKey::End),
            ModifiersState::empty(),
            KeyEncoding::Legacy
        ),
        Some("\x1b[F".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::PageUp),
            ModifiersState::empty(),
            KeyEncoding::Legacy
        ),
        Some("\x1b[5~".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::PageDown),
            ModifiersState::empty(),
            KeyEncoding::Legacy
        ),
        Some("\x1b[6~".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::Delete),
            ModifiersState::empty(),
            KeyEncoding::Legacy
        ),
        Some("\x1b[3~".into())
    );
    assert_eq!(
        enc(
            &named(NamedKey::Insert),
            ModifiersState::empty(),
            KeyEncoding::Legacy
        ),
        Some("\x1b[2~".into())
    );
}

#[test]
fn keyboard_xterm_modify_other_keys() {
    assert_eq!(
        enc(
            &named(NamedKey::ArrowUp),
            ModifiersState::ALT,
            KeyEncoding::ModifyOtherKeys(1)
        ),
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
        enc(
            &named(NamedKey::PageUp),
            ModifiersState::SHIFT,
            KeyEncoding::ModifyOtherKeys(1)
        ),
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
    assert_eq!(
        enc(&Key::Character("a".into()), ModifiersState::empty(), k),
        Some("a".into())
    );
    assert_eq!(
        enc(&named(NamedKey::ArrowUp), ModifiersState::empty(), k),
        Some("\x1b[A".into())
    );
    assert_eq!(
        enc(&named(NamedKey::PageUp), ModifiersState::empty(), k),
        Some("\x1b[5~".into())
    );
    assert_eq!(
        enc(&named(NamedKey::Enter), ModifiersState::empty(), k),
        Some("\r".into())
    );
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
    assert_eq!(
        enc(&Key::Character("a".into()), ModifiersState::SHIFT, k),
        Some("A".into())
    );
    assert_eq!(
        enc(
            &Key::Character("a".into()),
            ModifiersState::CONTROL | ModifiersState::SHIFT,
            k,
        ),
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
    let ev =
        |key: &Key, mods: ModifiersState, kind: KeyEventKind| encode_key_event(key, mods, k, kind);
    assert_eq!(
        ev(
            &Key::Character("a".into()),
            ModifiersState::CONTROL,
            KeyEventKind::Release
        ),
        Some("\x1b[97;5:3u".into())
    );
    assert_eq!(
        ev(
            &named(NamedKey::ArrowUp),
            ModifiersState::empty(),
            KeyEventKind::Release
        ),
        Some("\x1b[1;1:3A".into())
    );
    assert_eq!(
        ev(
            &named(NamedKey::ArrowLeft),
            ModifiersState::CONTROL,
            KeyEventKind::Repeat
        ),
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
    assert_eq!(
        enc(&named(NamedKey::Tab), ModifiersState::empty(), dis),
        Some("\t".into())
    );
    assert_eq!(
        enc(&named(NamedKey::Enter), ModifiersState::empty(), dis),
        Some("\r".into())
    );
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
        enc(
            &named(NamedKey::AudioVolumeMute),
            ModifiersState::empty(),
            k
        ),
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
        enc(
            &named(NamedKey::Enter),
            ModifiersState::ALT,
            KeyEncoding::ModifyOtherKeys(2)
        ),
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
