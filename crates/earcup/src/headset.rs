//! What is known about the connected product. A setting that is `None` or empty
//! is one the product said it does not have, and the window leaves it out.

use bmap::mode::parse_favorites;
use bmap::settings::*;
use bmap::{Address, Immersive, Live, Mode, Model, Op, Packet, at};

/// How a product without modes, or alongside them, sets noise cancelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoiseControl {
    /// `[31.10]`, second generation models.
    Live,
    /// `[1.5]`, for example the Noise Cancelling Headphones 700.
    Level,
    /// `[1.6]`, the QuietComfort 35.
    Switch,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Headset {
    pub product: u16,
    pub model_name: String,
    pub name: String,
    pub firmware: String,
    pub serial: String,
    pub battery: Vec<Battery>,

    pub modes: Vec<Mode>,
    pub current_mode: Option<u8>,
    /// The current mode is playing with a change that is not saved in it.
    pub adjusted: bool,
    /// Total number of mode slots, which the favorites message needs.
    pub mode_slots: u8,
    pub min_favorites: u8,
    pub remember_mode: Option<bool>,

    pub live: Option<Live>,
    pub noise_level: Option<NoiseLevel>,
    pub noise_switch: Option<u8>,
    pub immersive: Option<Immersive>,
    pub can_recenter: bool,

    pub eq: Vec<EqBand>,
    pub volume: Option<Volume>,
    pub shortcut: Option<Shortcut>,
    pub self_voice: Option<SelfVoice>,
    pub auto_off: Option<u16>,
    pub auto_pause: Option<bool>,
    pub auto_answer: Option<bool>,
    pub prompts: Option<Prompts>,

    pub multipoint: Option<Multipoint>,
    pub paired: Vec<PairedDevice>,
    pub can_pair: bool,
    pub can_power_off: bool,
}

impl Headset {
    /// Takes in anything the headphones say, whether it was asked for or not.
    pub fn apply(&mut self, packet: &Packet) {
        if !matches!(packet.op, Op::Status | Op::Result) || packet.payload.is_empty() {
            return;
        }
        let bytes = packet.payload.as_slice();
        let on = bytes[0] == 1;
        match packet.address {
            at::PRODUCT_ID if bytes.len() >= 2 => {
                self.product = u16::from_be_bytes([bytes[0], bytes[1]]);
                self.model_name = match bmap::model::find(self.product) {
                    Some(Model { name, .. }) => name.to_owned(),
                    None => format!("Bose product {:04X}", self.product),
                };
            }
            at::FIRMWARE => self.firmware = String::from_utf8_lossy(bytes).into_owned(),
            at::SERIAL => {
                self.serial = bytes.iter().filter(|b| b.is_ascii_graphic()).map(|&b| b as char).collect()
            }
            at::PRODUCT_NAME => self.name = parse_product_name(bytes),
            at::BATTERY => self.battery = parse_battery(bytes),

            at::MODE_COUNT if bytes.len() >= 2 => {
                self.mode_slots = bytes[0].saturating_add(bytes[1]);
                self.min_favorites = bytes.get(6).copied().unwrap_or(1);
            }
            at::CURRENT_MODE if bytes[0] == 0xff => self.adjusted = true,
            at::CURRENT_MODE => {
                self.current_mode = Some(bytes[0]);
                self.adjusted = false;
            }
            at::MODE => {
                if let Some(mode) = Mode::parse(bytes) {
                    match self.modes.binary_search_by_key(&mode.index, |m| m.index) {
                        Ok(at) => self.modes[at] = mode,
                        Err(at) => self.modes.insert(at, mode),
                    }
                }
            }
            at::FAVORITES => {
                let favorites = parse_favorites(bytes);
                self.mode_slots = bytes[0];
                for mode in &mut self.modes {
                    mode.favorite = favorites.contains(&mode.index);
                }
            }
            at::REMEMBER_MODE => self.remember_mode = Some(on),

            at::LIVE => self.live = Live::parse(bytes),
            at::NOISE_LEVEL => self.noise_level = parse_noise_level(bytes),
            at::NOISE_SWITCH => self.noise_switch = Some(bytes[0]),
            at::IMMERSIVE => self.immersive = Some(Immersive::from_byte(bytes[0])),
            // The answer to a recenter request is a single byte. Only the
            // stored orientation says that the feature exists.
            at::RECENTER if bytes.len() > 1 => self.can_recenter = true,

            at::EQ => self.eq = parse_eq(bytes),
            at::VOLUME => self.volume = parse_volume(bytes),
            at::SHORTCUT => self.shortcut = parse_shortcut(bytes),
            at::SELF_VOICE => self.self_voice = parse_self_voice(bytes),
            at::AUTO_OFF => self.auto_off = parse_auto_off(bytes),
            at::AUTO_PAUSE => self.auto_pause = Some(on),
            at::AUTO_ANSWER => self.auto_answer = Some(on),
            at::PROMPTS => self.prompts = parse_prompts(bytes),

            at::MULTIPOINT => self.multipoint = parse_multipoint(bytes),
            at::PAIRED_DEVICE => {
                if let Some(device) = parse_paired_device(bytes) {
                    match self.paired.iter_mut().find(|d| d.address == device.address) {
                        Some(known) => *known = device,
                        None => self.paired.push(device),
                    }
                }
            }
            at::PAIRING => self.can_pair = true,
            at::POWER => self.can_power_off = true,
            _ => {}
        }
    }

    /// Everything read once after connecting, besides modes and paired devices.
    pub const READS: &[Address] = &[
        at::PRODUCT_ID,
        at::PRODUCT_NAME,
        at::BATTERY,
        at::FIRMWARE,
        at::SERIAL,
        at::MODE_COUNT,
        at::CURRENT_MODE,
        at::REMEMBER_MODE,
        at::LIVE,
        at::NOISE_LEVEL,
        at::NOISE_SWITCH,
        at::IMMERSIVE,
        at::RECENTER,
        at::EQ,
        at::VOLUME,
        at::SHORTCUT,
        at::SELF_VOICE,
        at::AUTO_OFF,
        at::AUTO_PAUSE,
        at::AUTO_ANSWER,
        at::PROMPTS,
        at::MULTIPOINT,
        at::PAIRING,
        at::POWER,
    ];

    pub fn mode(&self, index: u8) -> Option<&Mode> {
        self.modes.iter().find(|m| m.index == index)
    }

    pub fn current(&self) -> Option<&Mode> {
        self.mode(self.current_mode?)
    }

    /// Modes you can switch to, leaving out the empty slots.
    pub fn listed_modes(&self) -> impl Iterator<Item = &Mode> {
        self.modes.iter().filter(|m| !m.is_free_slot() && !m.name.is_empty())
    }

    pub fn free_slot(&self) -> Option<&Mode> {
        self.modes.iter().find(|m| m.is_free_slot())
    }

    /// Two of them, with something to touch where headphones have a button.
    pub fn is_earbuds(&self) -> bool {
        self.battery.iter().any(|b| matches!(b.part, Part::Left | Part::Right))
    }

    /// The level in `[1.5]` can be read almost everywhere, but products with
    /// modes refuse to have it written, apart from the first QC Earbuds.
    pub fn noise_control(&self) -> Option<NoiseControl> {
        if self.live.is_some() {
            Some(NoiseControl::Live)
        } else if self.noise_level.is_some()
            && (self.current_mode.is_none() || self.product == bmap::model::QC_EARBUDS)
        {
            Some(NoiseControl::Level)
        } else if self.noise_switch.is_some() {
            Some(NoiseControl::Switch)
        } else {
            None
        }
    }

    pub fn immersive_now(&self) -> Option<Immersive> {
        self.immersive.or(self.live.map(|live| live.immersive))
    }

    /// From 0, everything outside is cancelled, to 10, everything comes in.
    pub fn openness(&self) -> Option<u8> {
        if let Some(live) = self.live {
            return Some(match live {
                Live { wind_block: true, .. } => 0,
                Live { cancelling: false, .. } => 7,
                _ => live.openness,
            });
        }
        if let Some(mode) = self.current().filter(|m| m.understood) {
            return Some(if mode.wind_block { 0 } else { mode.openness });
        }
        if let Some(level) = self.noise_level {
            let step = level.step as u16 * 10 / (level.steps as u16 - 1);
            return Some(if level.on { step as u8 } else { 7 });
        }
        self.noise_switch.map(|value| match value {
            1 => 0,
            2 | 3 => 4,
            _ => 7,
        })
    }

    /// One figure for the whole product: the lower earbud, not the case.
    pub fn charge(&self) -> Option<u8> {
        let of = |wanted: &[Part]| {
            self.battery.iter().filter(|b| wanted.contains(&b.part)).map(|b| b.percent).min()
        };
        of(&[Part::Whole]).or_else(|| of(&[Part::Left, Part::Right]))
    }
}
