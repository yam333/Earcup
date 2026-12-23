//! The control protocol Bose headphones, earbuds and speakers speak over
//! Bluetooth, as far as it is known. This crate only turns bytes into values
//! and back. It does no input or output.

pub mod mode;
pub mod model;
pub mod packet;
pub mod settings;

pub use mode::{Immersive, Live, Mode};
pub use model::Model;
pub use packet::{Address, Decoder, Op, Packet, Refusal};

/// Where each setting lives.
pub mod at {
    use crate::Address;

    pub const PROTOCOL_VERSION: Address = Address(0, 1);
    pub const PRODUCT_ID: Address = Address(0, 3);
    pub const FIRMWARE: Address = Address(0, 5);
    pub const SERIAL: Address = Address(0, 7);
    pub const PRODUCT_NAME: Address = Address(1, 2);
    pub const PROMPTS: Address = Address(1, 3);
    pub const AUTO_OFF: Address = Address(1, 4);
    pub const NOISE_LEVEL: Address = Address(1, 5);
    pub const NOISE_SWITCH: Address = Address(1, 6);
    pub const EQ: Address = Address(1, 7);
    pub const SHORTCUT: Address = Address(1, 9);
    pub const MULTIPOINT: Address = Address(1, 10);
    pub const SELF_VOICE: Address = Address(1, 11);
    pub const AUTO_PAUSE: Address = Address(1, 24);
    pub const AUTO_ANSWER: Address = Address(1, 27);
    pub const BATTERY: Address = Address(2, 2);
    pub const CONNECT: Address = Address(4, 1);
    pub const DISCONNECT: Address = Address(4, 2);
    pub const FORGET: Address = Address(4, 3);
    pub const PAIRED: Address = Address(4, 4);
    pub const PAIRED_DEVICE: Address = Address(4, 5);
    pub const PAIRING: Address = Address(4, 8);
    pub const VOLUME: Address = Address(5, 5);
    pub const IMMERSIVE: Address = Address(5, 15);
    pub const RECENTER: Address = Address(5, 17);
    pub const POWER: Address = Address(7, 4);
    pub const NOTIFY: Address = Address(9, 2);
    pub const MODE_COUNT: Address = Address(31, 2);
    pub const CURRENT_MODE: Address = Address(31, 3);
    pub const REMEMBER_MODE: Address = Address(31, 5);
    pub const MODE: Address = Address(31, 6);
    pub const FAVORITES: Address = Address(31, 8);
    pub const DELETE_MODE: Address = Address(31, 9);
    pub const LIVE: Address = Address(31, 10);
}

/// Asks the headphones to report changes made elsewhere, such as on the
/// earcup or in the phone app, in the blocks this app shows.
pub fn subscribe() -> Packet {
    let blocks: u32 = 1 << 1 | 1 << 2 | 1 << 4 | 1 << 5 | 1 << 31;
    let mut payload = vec![1];
    payload.extend(blocks.to_be_bytes());
    Packet::new(at::NOTIFY, Op::SetGet, payload)
}
