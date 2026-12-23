//! Replies captured from real products. The QC Ultra Headphones ones come from
//! firmware 1.6.7; the rest are quoted in the bosectl protocol notes.

use bmap::mode::{encode_favorites, parse_favorites, prompt_for};
use bmap::settings::*;
use bmap::{Immersive, Live, Mode};

/// Builds a 47-byte status from its head, name and tail.
fn status(head: [u8; 6], name: &str, tail: &[u8]) -> Vec<u8> {
    let mut out = head.to_vec();
    out.extend(name.as_bytes());
    out.resize(38, 0);
    out.extend(tail);
    out
}

#[test]
fn built_in_modes() {
    let quiet = Mode::parse(&status([0, 0, 1, 0, 0, 0], "Quiet", &[0; 9])).unwrap();
    assert_eq!((quiet.name.as_str(), quiet.openness, quiet.custom), ("Quiet", 0, false));
    assert!(!quiet.editable.anything());

    let aware = Mode::parse(&status([1, 0, 2, 0, 0, 1], "Aware", &[0, 0, 0, 2, 0x0a, 0, 0, 0, 0])).unwrap();
    assert_eq!(aware.openness, 10);
    assert!(aware.favorite);
    assert!(aware.editable.active_sense() && !aware.editable.noise());

    let immersion = Mode::parse(&status([2, 0, 0x22, 0, 0, 0], "Immersion", &[0, 0, 0, 0, 0, 0, 2, 0, 0])).unwrap();
    assert_eq!(immersion.immersive, Immersive::Motion);
}

#[test]
fn custom_mode_survives_a_round_trip() {
    let bytes = status([5, 0, 0x0e, 1, 1, 0], "Test é", &[0, 0, 0, 0x0d, 4, 0, 1, 1, 0]);
    let mode = Mode::parse(&bytes).unwrap();
    assert_eq!((mode.name.as_str(), mode.openness, mode.immersive), ("Test é", 4, Immersive::Still));
    assert!(mode.custom && mode.in_use && !mode.is_free_slot());
    assert!(mode.editable.noise() && mode.editable.immersive() && mode.editable.wind_block());

    let write = mode.encode();
    assert_eq!(write.len(), 39);
    assert_eq!(&write[..3], [5, 0, 0x0e]);
    assert_eq!(&write[35..], [4, 0, 1, 0]);
}

#[test]
fn second_generation_modes_write_forty_bytes() {
    let bytes = status([4, 0, 0x0a, 1, 1, 0], "Home", &[0, 0, 0, 0x1d, 3, 0, 2, 1, 1, 1]);
    let mode = Mode::parse(&bytes).unwrap();
    assert_eq!(mode.cancelling, Some(true));
    assert!(mode.wind_block);
    assert_eq!(mode.encode().len(), 40);
}

#[test]
fn empty_slot() {
    let mode = Mode::parse(&status([6, 0, 0, 1, 0, 0], "None", &[0, 0, 0, 0x0d, 0x0a, 0, 0, 1, 0])).unwrap();
    assert!(mode.is_free_slot());
}

#[test]
fn unknown_mode_layout_is_read_only() {
    let mode = Mode::parse(&status([2, 0, 1, 1, 1, 0], "Quiet", &[9; 6])).unwrap();
    assert!(!mode.custom && !mode.editable.anything() && !mode.understood);
    assert!(Mode::parse(&[0; 43]).is_none());
}

#[test]
fn renaming_picks_the_spoken_name_and_never_splits_a_letter() {
    let mut mode = Mode::parse(&status([6, 0, 0, 1, 0, 0], "None", &[0; 9])).unwrap();
    mode.rename(" focus ");
    assert_eq!((mode.name.as_str(), mode.prompt), ("focus", [0, 13]));
    mode.rename(&"é".repeat(20));
    assert_eq!(mode.name, "é".repeat(15));
    assert_eq!(mode.prompt, [0, 0]);
    assert_eq!(prompt_for(""), 0);
    mode.rename(&format!("{} night", "a".repeat(30)));
    assert_eq!(mode.name, "a".repeat(30), "a cut can leave a space at the end");
}

#[test]
fn favorites() {
    assert_eq!(parse_favorites(&[0x0a, 0x00, 0x0a]), [1, 3]);
    assert_eq!(encode_favorites(10, &[0, 1, 3]), [0x0a, 0x00, 0x0b]);
    assert_eq!(encode_favorites(10, &[9]), [0x0a, 0x02, 0x00]);
    assert_eq!(parse_favorites(&[0x0a, 0x02, 0x00]), [9]);
    // The QuietComfort 45 has four modes and sends a single mask byte.
    assert_eq!(parse_favorites(&[4, 3]), [0, 1]);
    assert!(parse_favorites(&[]).is_empty());
}

#[test]
fn battery() {
    let headphones = parse_battery(&[0x3c, 0xff, 0xff, 0]);
    assert_eq!(headphones, [Battery { part: Part::Whole, percent: 60, minutes_left: None }]);

    let earbuds = parse_battery(&[60, 255, 255, 1, 62, 255, 255, 2, 80, 255, 255, 3, 60, 1, 4, 4]);
    assert_eq!(earbuds.len(), 4);
    assert_eq!(earbuds[2].part, Part::Case);
    assert_eq!(earbuds[3].minutes_left, Some(260));

    assert!(parse_battery(&[255, 255, 255, 3]).is_empty());
    assert_eq!(parse_battery(&[80])[0].percent, 80);
}

#[test]
fn equalizer() {
    let bands = parse_eq(&[0xf6, 0x0a, 0xfa, 0, 0xf6, 0x0a, 4, 1, 0xf6, 0x0a, 2, 2]);
    assert_eq!(bands.iter().map(|b| b.value).collect::<Vec<_>>(), [-6, 4, 2]);
    assert_eq!((bands[0].min, bands[0].max), (-10, 10));
    assert_eq!(encode_eq(0, -6), [0xfa, 0]);
}

#[test]
fn auto_off() {
    for (bytes, minutes) in [([0xb4, 0, 0], 180), ([0xa0, 0, 5], 1440), ([0, 0, 0], 0), ([0x3c, 0, 0], 60)] {
        assert_eq!(parse_auto_off(&bytes), Some(minutes));
    }
    assert_eq!(encode_auto_off(180), [0xb4]);
    assert_eq!(encode_auto_off(1440), [0xa0, 5]);
    assert_eq!(encode_auto_off(0), [0]);
}

#[test]
fn prompts() {
    let prompts = parse_prompts(&[0xc1, 0, 1, 0x81, 0x5e, 1, 1]).unwrap();
    assert!(!prompts.enabled);
    assert_eq!(prompts.language, 1);
    assert_eq!(prompts.languages, [1, 2, 3, 4, 6, 8, 15, 16]);
    assert_eq!(prompts.say_battery, Some(true));
    assert_eq!(Prompts { enabled: true, ..prompts }.encode(), [0x21, 1]);
    // The Noise Cancelling Headphones 700 has no battery announcement byte.
    assert_eq!(parse_prompts(&[0x21, 0, 0, 0x81, 0x5e]).unwrap().encode(), [0x21]);
}

#[test]
fn shortcut() {
    let ultra = parse_shortcut(&[0x80, 9, 3, 0, 9, 0x40, 0x0a]).unwrap();
    assert_eq!(ultra.offered, [1, 3, 14, 16, 19]);
    assert!(ultra.offered.iter().all(|&a| action_name(a).is_some()));
    let qc35 = parse_shortcut(&[0x10, 4, 1, 7]).unwrap();
    assert_eq!(qc35.offered, [1, 2]);
}

#[test]
fn small_settings() {
    assert_eq!(parse_self_voice(&[1, 2, 0x0f]), Some(SelfVoice { level: 2, offered: 0x0f }));
    assert_eq!(parse_multipoint(&[7]), Some(Multipoint { on: true, can_change: true }));
    assert_eq!(parse_multipoint(&[6]), Some(Multipoint { on: false, can_change: true }));
    assert_eq!(parse_multipoint(&[3]), Some(Multipoint { on: true, can_change: false }));
    assert_eq!(parse_multipoint(&[0]), None);
    assert_eq!(parse_volume(&[0x20, 0x11]), Some(Volume { level: 17, max: 31 }));
    assert_eq!(parse_volume(&[0, 0]), None);
    assert_eq!(parse_noise_level(&[0x0b, 0x0a, 3]), Some(NoiseLevel { steps: 11, step: 10, on: true }));
    assert_eq!(parse_noise_level(&[0, 0, 0]), None);
    assert_eq!(Live::parse(&[5, 0, 1, 0, 1]).unwrap().encode(), [5, 0, 1, 0, 1]);
}

#[test]
fn paired_devices() {
    let list = parse_paired(&[3, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    assert_eq!(list, [[1, 2, 3, 4, 5, 6], [7, 8, 9, 10, 11, 12]]);
    let device = parse_paired_device(b"\x01\x02\x03\x04\x05\x06\x03\x02\x03DESK").unwrap();
    assert_eq!((device.name.as_str(), device.connected, device.is_self), ("DESK", true, true));
    assert!(parse_paired_device(&[1, 2, 3]).is_none());
}

#[test]
fn product_names() {
    assert_eq!(parse_product_name(b"\0Kitchen"), "Kitchen");
    assert_eq!(check_product_name(" Sam's pair "), Ok("Sam's pair"));
    assert_eq!(check_product_name("   "), Err(NameProblem::Empty));
    assert_eq!(check_product_name("a/b"), Err(NameProblem::Symbol('/')));
    assert_eq!(check_product_name(&"é".repeat(14)), Err(NameProblem::TooLong));
}

#[test]
fn models_are_unique() {
    let mut ids: Vec<_> = bmap::model::MODELS.iter().map(|m| m.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), bmap::model::MODELS.len());
}

#[test]
fn addresses() {
    assert!(bmap::model::made_by_bose(0x0452_c700_0001));
    assert!(bmap::model::made_by_bose(0x000c_8a12_3456));
    assert!(!bmap::model::made_by_bose(0x0050_b700_0001), "Boser is someone else");
}
