use super::{
    apply_minimum_track_size, client_pointer_position, decode_utf16_unit,
    key_from_utf16_translation, key_location, modifier_state, named_key,
    normalize_shortcut_key_state, physical_key_code, signed_high_word, signed_low_word,
    window_rect_position_and_extent,
};
use crate::input::{Key, KeyCode, KeyLocation, NamedKey, PhysicalKey};
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_SPACE};
use windows::Win32::UI::WindowsAndMessaging::MINMAXINFO;

#[test]
fn packed_mouse_coordinates_preserve_negative_values() {
    let packed = ((-20_i16 as u16 as u32) << 16) | (-10_i16 as u16 as u32);
    assert_eq!(signed_low_word(packed as isize), -10);
    assert_eq!(signed_high_word(packed as isize), -20);
    assert_eq!(
        client_pointer_position(LPARAM(packed as isize)),
        (-10.0, -20.0)
    );
}

#[test]
fn width_only_minimum_raises_width_without_weakening_platform_height() {
    let mut info = MINMAXINFO::default();
    info.ptMinTrackSize.x = 112;
    info.ptMinTrackSize.y = 96;

    apply_minimum_track_size(&mut info, (736, 0));

    assert_eq!(info.ptMinTrackSize.x, 736);
    assert_eq!(info.ptMinTrackSize.y, 96);
}

#[test]
fn dpi_suggested_rect_preserves_position_and_outer_extent() {
    assert_eq!(
        window_rect_position_and_extent(RECT {
            left: -1200,
            top: 80,
            right: 80,
            bottom: 800,
        })
        .unwrap(),
        (-1200, 80, 1280, 720)
    );
}

#[test]
fn native_translation_and_resize_metadata_do_not_clip_malformed_results() {
    assert!(key_from_utf16_translation(&[0xD800], 1).is_err());
    assert!(key_from_utf16_translation(&[65], 2).is_err());
    assert!(key_from_utf16_translation(&[], i32::MIN).is_err());
    assert!(
        window_rect_position_and_extent(RECT {
            left: i32::MIN,
            right: i32::MAX,
            top: 0,
            bottom: 1
        })
        .is_err()
    );
    assert!(
        window_rect_position_and_extent(RECT {
            left: 1,
            right: 0,
            top: 0,
            bottom: 1
        })
        .is_err()
    );
}

#[test]
fn control_is_removed_for_character_translation_but_alt_graph_is_preserved() {
    let mut shortcut = [0; 256];
    shortcut[VK_CONTROL.0 as usize] = 0x80;
    shortcut[VK_LCONTROL.0 as usize] = 0x80;
    normalize_shortcut_key_state(&mut shortcut);
    assert_eq!(shortcut[VK_CONTROL.0 as usize], 0);
    assert_eq!(shortcut[VK_LCONTROL.0 as usize], 0);

    let mut alt_graph = [0; 256];
    alt_graph[VK_CONTROL.0 as usize] = 0x80;
    alt_graph[VK_LMENU.0 as usize] = 0x80;
    normalize_shortcut_key_state(&mut alt_graph);
    assert_eq!(alt_graph[VK_CONTROL.0 as usize], 0x80);
}

#[test]
fn alt_graph_is_not_exposed_as_an_application_ctrl_alt_chord() {
    let modifiers = modifier_state(false, true, true, false, true);

    assert!(modifiers.alt_graph_key());
    assert!(!modifiers.control_key());
    assert!(!modifiers.alt_key());

    let explicit_chord = modifier_state(false, true, true, false, false);
    assert!(!explicit_chord.alt_graph_key());
    assert!(explicit_chord.control_key());
    assert!(explicit_chord.alt_key());
}

#[test]
fn printable_and_dead_translations_keep_logical_identity() {
    assert_eq!(
        key_from_utf16_translation(&[b' ' as u16], 1).unwrap(),
        Some(Key::Character(" ".into()))
    );
    assert_eq!(
        key_from_utf16_translation(&[b'^' as u16], -1).unwrap(),
        Some(Key::Dead(Some('^')))
    );
}

#[test]
fn space_virtual_key_has_semantic_logical_identity() {
    assert_eq!(named_key(VK_SPACE), Some(NamedKey::Space));
}

#[test]
fn extended_scan_codes_distinguish_numpad_and_right_modifiers() {
    assert_eq!(physical_key_code(0x1c, false), Some(KeyCode::Enter));
    assert_eq!(physical_key_code(0x1c, true), Some(KeyCode::NumpadEnter));
    assert_eq!(physical_key_code(0x1d, true), Some(KeyCode::ControlRight));
    assert_eq!(
        key_location(PhysicalKey::Code(KeyCode::NumpadEnter)),
        KeyLocation::Numpad
    );
    assert_eq!(
        key_location(PhysicalKey::Code(KeyCode::ControlRight)),
        KeyLocation::Right
    );
}

#[test]
fn wm_char_surrogate_pairs_produce_one_unicode_scalar() {
    let mut pending = None;
    assert_eq!(decode_utf16_unit(&mut pending, 0xd83d), None);
    assert_eq!(decode_utf16_unit(&mut pending, 0xde00), Some('😀'));
    assert_eq!(pending, None);
    assert_eq!(decode_utf16_unit(&mut pending, b'a' as u16), Some('a'));
}
