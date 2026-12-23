//! Listening modes, block 31.

/// Longest mode name the headphones store, in bytes.
pub const MAX_NAME: usize = 31;

/// Names the headphones can say out loud. The position is the prompt number.
pub const SPOKEN_NAMES: [&str; 37] = [
    "", "Quiet", "Aware", "Transparent", "Transparency", "Masking", "Comfort", "Commute", "Outdoor",
    "Workout", "Home", "Work", "Music", "Focus", "Relax", "Flight", "Airport", "Driving",
    "Training", "Gym", "Run", "Walk", "Hike", "Talk", "Call", "Whisper", "Hearing", "Learn",
    "Podcast", "Audiobook", "Calm", "Sleep", "Meditate", "Yoga", "Immersion", "Stereo", "Cinema",
];

/// Prompt number for a name, or 0 if the headphones have no recording of it.
pub fn prompt_for(name: &str) -> u8 {
    let name = name.trim();
    if name.is_empty() {
        return 0;
    }
    SPOKEN_NAMES.iter().position(|spoken| spoken.eq_ignore_ascii_case(name)).unwrap_or(0) as u8
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Immersive {
    #[default]
    Off,
    /// The sound stage stays where it is when you turn your head.
    Still,
    /// The sound stage turns with you.
    Motion,
}

impl Immersive {
    pub fn from_byte(byte: u8) -> Immersive {
        match byte {
            1 => Immersive::Still,
            2 => Immersive::Motion,
            _ => Immersive::Off,
        }
    }
}

/// Which parts of a mode the headphones let you change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Editable(u8);

impl Editable {
    pub fn noise(self) -> bool {
        self.0 & 0x01 != 0
    }
    pub fn active_sense(self) -> bool {
        self.0 & 0x02 != 0
    }
    pub fn immersive(self) -> bool {
        self.0 & 0x04 != 0
    }
    pub fn wind_block(self) -> bool {
        self.0 & 0x08 != 0
    }
    pub fn cancelling(self) -> bool {
        self.0 & 0x10 != 0
    }
    pub fn anything(self) -> bool {
        self.0 & 0x1f != 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mode {
    pub index: u8,
    pub prompt: [u8; 2],
    pub name: String,
    /// A slot you can fill, rename and delete, as opposed to a built-in mode.
    pub custom: bool,
    /// Only meaningful for custom slots: false while the slot is empty.
    pub in_use: bool,
    pub favorite: bool,
    pub editable: Editable,
    /// False if the rest is a guess, because this product stores modes in a
    /// form nobody has worked out.
    pub understood: bool,
    /// 0 cancels the most, 10 lets everything through.
    pub openness: u8,
    pub active_sense: bool,
    pub immersive: Immersive,
    pub wind_block: bool,
    /// Second generation models can switch cancelling off entirely.
    pub cancelling: Option<bool>,
}

impl Mode {
    /// Reads a `[31.6]` status. First generation models send 47 bytes, second
    /// generation models 48. The first QuietComfort Earbuds send 44, and what
    /// their last bytes mean is not known, so those modes come out read-only.
    pub fn parse(payload: &[u8]) -> Option<Mode> {
        if payload.len() < 44 {
            return None;
        }
        let name = &payload[6..38];
        let name = &name[..name.iter().position(|&b| b == 0).unwrap_or(name.len())];
        let known_layout = payload.len() >= 47;
        let field = |at: usize| if known_layout { payload[at] } else { 0 };
        Some(Mode {
            index: payload[0],
            prompt: [payload[1], payload[2]],
            name: String::from_utf8_lossy(name).into_owned(),
            custom: known_layout && payload[3] == 1,
            in_use: payload[4] == 1,
            favorite: payload[5] == 1,
            editable: Editable(field(41)),
            understood: known_layout,
            openness: field(42).min(10),
            active_sense: field(43) == 1,
            immersive: Immersive::from_byte(field(44)),
            wind_block: field(46) == 1,
            cancelling: payload.get(47).map(|&b| b == 1),
        })
    }

    /// The payload that writes this mode back: 39 bytes, or 40 on models that
    /// have the extra on/off byte. The other length is refused.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![self.index, self.prompt[0], self.prompt[1]];
        let name = clip(&self.name, MAX_NAME);
        out.extend(name.as_bytes());
        out.resize(3 + 32, 0);
        out.extend([
            self.openness,
            self.active_sense as u8,
            self.immersive as u8,
            self.wind_block as u8,
        ]);
        out.extend(self.cancelling.map(u8::from));
        out
    }

    pub fn is_free_slot(&self) -> bool {
        self.custom && !self.in_use
    }

    pub fn rename(&mut self, name: &str) {
        self.name = fit_name(name).to_owned();
        self.prompt = [0, prompt_for(&self.name)];
    }
}

/// A name as it will be stored: without spaces around it, and not too long.
pub fn fit_name(name: &str) -> &str {
    clip(name.trim(), MAX_NAME).trim_end()
}

/// Cuts at a character boundary so a name never ends in half a letter.
pub(crate) fn clip(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `[31.8]`: the modes the button on the earcup steps through.
pub fn parse_favorites(payload: &[u8]) -> Vec<u8> {
    let Some((&count, mask)) = payload.split_first() else { return Vec::new() };
    (0..count)
        .filter(|&mode| {
            let from_end = mode as usize / 8;
            from_end < mask.len() && mask[mask.len() - 1 - from_end] & (1 << (mode % 8)) != 0
        })
        .collect()
}

pub fn encode_favorites(count: u8, favorites: &[u8]) -> Vec<u8> {
    let bytes = (count as usize).div_ceil(8);
    let mut out = vec![0; 1 + bytes];
    out[0] = count;
    for &mode in favorites.iter().filter(|&&mode| mode < count) {
        out[bytes - mode as usize / 8] |= 1 << (mode % 8);
    }
    out
}

/// `[31.10]` on second generation models: what is playing out right now,
/// separate from the stored modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Live {
    pub openness: u8,
    pub immersive: Immersive,
    pub wind_block: bool,
    pub cancelling: bool,
}

impl Live {
    pub fn parse(payload: &[u8]) -> Option<Live> {
        let &[openness, _, immersive, wind, cancelling, ..] = payload else { return None };
        Some(Live {
            openness: openness.min(10),
            immersive: Immersive::from_byte(immersive),
            wind_block: wind == 1,
            cancelling: cancelling == 1,
        })
    }

    pub fn encode(self) -> [u8; 5] {
        // The second byte would switch on automatic levels, which is refused.
        [self.openness, 0, self.immersive as u8, self.wind_block as u8, self.cancelling as u8]
    }
}
