//! Everything outside the listening modes.

/// Longest product name the Bose app accepts, in bytes.
pub const MAX_PRODUCT_NAME: usize = 26;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Whole,
    Left,
    Right,
    Case,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub part: Part,
    pub percent: u8,
    pub minutes_left: Option<u16>,
}

/// `[2.2]`: one four-byte record for headphones, several for earbuds. A part
/// that is out of reach reports 255 percent and is left out.
pub fn parse_battery(payload: &[u8]) -> Vec<Battery> {
    payload
        .chunks(4)
        .filter(|record| record[0] <= 100)
        .filter_map(|record| {
            let minutes = match record {
                [_, high, low, ..] => Some(u16::from_be_bytes([*high, *low])),
                _ => None,
            };
            Some(Battery {
                part: match record.get(3).copied().unwrap_or(0) {
                    0 | 4 => Part::Whole,
                    1 => Part::Right,
                    2 => Part::Left,
                    3 => Part::Case,
                    _ => return None,
                },
                percent: record[0],
                minutes_left: minutes.filter(|&m| m != 0xffff),
            })
        })
        .collect()
}

/// `[1.2]`: a flag byte, then the name.
pub fn parse_product_name(payload: &[u8]) -> String {
    let name = payload.get(1..).unwrap_or_default();
    String::from_utf8_lossy(name).trim_end_matches('\0').to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameProblem {
    Empty,
    TooLong,
    Symbol(char),
}

/// Applies the Bose app's own rule for product names.
pub fn check_product_name(name: &str) -> Result<&str, NameProblem> {
    let name = name.trim();
    if name.is_empty() {
        return Err(NameProblem::Empty);
    }
    if let Some(symbol) = name.chars().find(|c| !(c.is_alphanumeric() || " -'\u{2018}\u{2019}".contains(*c))) {
        return Err(NameProblem::Symbol(symbol));
    }
    if name.len() > MAX_PRODUCT_NAME {
        return Err(NameProblem::TooLong);
    }
    Ok(name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EqBand {
    pub id: u8,
    pub min: i8,
    pub max: i8,
    pub value: i8,
}

/// `[1.7]`: `[min, max, value, band]` for each band, all signed.
pub fn parse_eq(payload: &[u8]) -> Vec<EqBand> {
    payload
        .as_chunks()
        .0
        .iter()
        .map(|&[min, max, value, id]| EqBand { min: min as i8, max: max as i8, value: value as i8, id })
        .collect()
}

pub fn encode_eq(band: u8, value: i8) -> [u8; 2] {
    [value as u8, band]
}

/// `[1.4]` in minutes, 0 for never. The low byte comes first and the high byte
/// last, with an unused byte between them: 24 hours reads as `a0 00 05`.
pub fn parse_auto_off(payload: &[u8]) -> Option<u16> {
    match payload {
        [low] => Some(*low as u16),
        [low, _, high, ..] => Some(u16::from_le_bytes([*low, *high])),
        _ => None,
    }
}

pub fn encode_auto_off(minutes: u16) -> Vec<u8> {
    match minutes.to_le_bytes() {
        [low, 0] => vec![low],
        both => both.to_vec(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelfVoice {
    /// 0 off, 1 high, 2 medium, 3 low.
    pub level: u8,
    pub offered: u8,
}

/// `[1.11]`: `[persist, level, offered levels]`.
pub fn parse_self_voice(payload: &[u8]) -> Option<SelfVoice> {
    let &[_, level, ref rest @ ..] = payload else { return None };
    Some(SelfVoice { level, offered: rest.first().copied().unwrap_or(0x0f) })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompts {
    pub enabled: bool,
    pub language: u8,
    pub languages: Vec<u8>,
    /// Whether the battery level is read out at power-on. Newer models only.
    pub say_battery: Option<bool>,
}

/// `[1.3]`: flags and language, a four-byte mask of installed languages, an
/// unknown byte and the battery announcement.
pub fn parse_prompts(payload: &[u8]) -> Option<Prompts> {
    let flags = *payload.first()?;
    let languages = payload.get(1..5).map(bits).unwrap_or_default();
    Some(Prompts {
        enabled: flags & 0x20 != 0,
        language: flags & 0x1f,
        languages,
        say_battery: payload.get(6).map(|&b| b == 1),
    })
}

impl Prompts {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![(self.enabled as u8) << 5 | self.language & 0x1f];
        out.extend(self.say_battery.map(u8::from));
        out
    }
}

pub fn language_name(id: u8) -> &'static str {
    match id {
        0 => "English (UK)",
        1 => "English",
        2 => "French",
        3 => "Italian",
        4 => "German",
        5 => "Spanish (Spain)",
        6 => "Spanish",
        7 => "Portuguese",
        8 => "Mandarin",
        9 => "Korean",
        10 => "Russian",
        11 => "Polish",
        12 => "Hebrew",
        13 => "Turkish",
        14 => "Dutch",
        15 => "Japanese",
        16 => "Cantonese",
        17 => "Arabic",
        18 => "Swedish",
        19 => "Danish",
        20 => "Norwegian",
        21 => "Finnish",
        22 => "Hindi",
        _ => "Unknown",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub button: u8,
    pub gesture: u8,
    pub action: u8,
    pub offered: Vec<u8>,
}

/// `[1.9]`: which button, which gesture, what it does and what it could do.
pub fn parse_shortcut(payload: &[u8]) -> Option<Shortcut> {
    let &[button, gesture, action, ref rest @ ..] = payload else { return None };
    let mut offered = bits(&rest[..rest.len().min(4)]);
    offered.retain(|&action| action != 0);
    Some(Shortcut { button, gesture, action, offered })
}

pub fn action_name(action: u8) -> Option<&'static str> {
    Some(match action {
        1 => "Voice assistant",
        2 => "Noise cancelling",
        3 => "Battery level",
        4 => "Play or pause",
        5 => "More noise cancelling",
        6 => "Less noise cancelling",
        7 => "Wake word on or off",
        8 => "Switch device",
        9 => "Conversation mode",
        10 => "Next track",
        11 => "Previous track",
        12 => "Read notifications",
        13 => "Wind mode",
        14 => "Nothing",
        16 => "Spotify",
        17 => "Next mode",
        19 => "Immersive audio",
        20 => "Line in",
        21 => "Link speakers",
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Multipoint {
    pub on: bool,
    /// Some models report multipoint but do not let anyone turn it off.
    pub can_change: bool,
}

/// `[1.10]`: bit 0 on, bit 1 supported, bit 2 can be turned off.
pub fn parse_multipoint(payload: &[u8]) -> Option<Multipoint> {
    let flags = *payload.first()?;
    (flags & 0x02 != 0).then_some(Multipoint { on: flags & 1 != 0, can_change: flags & 4 != 0 })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    pub level: u8,
    pub max: u8,
}

/// `[5.5]`: highest level, then current level. The first byte moves between 31
/// and 32 on the QC Ultra Headphones; 31 is the real end of the scale.
pub fn parse_volume(payload: &[u8]) -> Option<Volume> {
    let &[max, level, ..] = payload else { return None };
    let max = if max == 32 { 31 } else { max };
    (max > 0).then_some(Volume { level: level.min(max), max })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoiseLevel {
    pub steps: u8,
    /// 0 cancels the most.
    pub step: u8,
    pub on: bool,
}

/// `[1.5]`: `[steps, step, flags]`.
pub fn parse_noise_level(payload: &[u8]) -> Option<NoiseLevel> {
    let &[steps, step, flags, ..] = payload else { return None };
    (steps > 1).then(|| NoiseLevel { steps, step: step.min(steps - 1), on: flags & 1 != 0 })
}

/// `[4.4]`: a count mask, then the six-byte address of every paired device.
pub fn parse_paired(payload: &[u8]) -> Vec<[u8; 6]> {
    payload.get(1..).unwrap_or_default().as_chunks().0.to_vec()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedDevice {
    pub address: [u8; 6],
    pub name: String,
    pub connected: bool,
    /// The device that is asking, which here is this PC.
    pub is_self: bool,
}

/// `[4.5]`: address, connection flags, two unknown bytes, name.
pub fn parse_paired_device(payload: &[u8]) -> Option<PairedDevice> {
    let address = payload.get(..6)?.try_into().ok()?;
    let flags = *payload.get(6)?;
    Some(PairedDevice {
        address,
        name: String::from_utf8_lossy(payload.get(9..).unwrap_or_default()).trim_end_matches('\0').to_owned(),
        connected: flags & 1 != 0,
        is_self: flags & 2 != 0,
    })
}

/// Set bits of a big-endian mask, counted from the last byte.
fn bits(mask: &[u8]) -> Vec<u8> {
    (0..mask.len() as u8 * 8).filter(|&n| mask[mask.len() - 1 - n as usize / 8] & (1 << (n % 8)) != 0).collect()
}
