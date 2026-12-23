//! Known products, by the Bluetooth product number they report.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    pub id: u16,
    pub name: &'static str,
}

/// Bluetooth SIG company number for Bose.
pub const VENDOR_BLUETOOTH: u16 = 0x009e;
/// USB vendor number for Bose, which some products report instead.
pub const VENDOR_USB: u16 = 0x05a7;

pub const QC_EARBUDS: u16 = 0x402f;

/// First three bytes of the Bluetooth addresses registered to Bose.
const PREFIXES: [u32; 14] = [
    0x000c8a, 0x0452c7, 0x08df1f, 0x2811a5, 0x2c41a1, 0x48221d, 0x4c875d, 0x60abd2, 0x68f21f, 0x782b64,
    0xacbf71, 0xbc87fa, 0xc87b23, 0xe458bc,
];

/// Recognizes a product that was renamed and doesn't say who made it.
pub fn made_by_bose(address: u64) -> bool {
    PREFIXES.contains(&((address >> 24) as u32))
}

const fn model(id: u16, name: &'static str) -> Model {
    Model { id, name }
}

pub const MODELS: &[Model] = &[
    model(0x400a, "AE2 SoundLink"),
    model(0x400c, "QuietComfort 35"),
    model(0x400d, "SoundLink Color II"),
    model(0x4010, "SoundLink Revolve"),
    model(0x4011, "SoundLink Revolve+"),
    model(0x4012, "SoundSport"),
    model(0x4013, "SoundSport Pulse"),
    model(0x4014, "QuietControl 30"),
    model(0x4015, "Hearphones"),
    model(0x4017, "SoundWear"),
    model(0x4018, "SoundSport Free"),
    model(0x4020, "QuietComfort 35 II"),
    model(0x4021, "ProFlight"),
    model(0x4022, "SoundLink Micro"),
    model(0x4024, "Noise Cancelling Headphones 700"),
    model(0x402b, "Hearphones II"),
    model(0x402c, "Frames"),
    model(0x402d, "Sport Earbuds"),
    model(QC_EARBUDS, "QuietComfort Earbuds"),
    model(0x4039, "QuietComfort 45"),
    model(0x403a, "Sport Open Earbuds"),
    model(0x404c, "Frames (2nd Gen)"),
    model(0x4060, "Frames Tempo"),
    model(0x4061, "Frames"),
    model(0x4062, "QuietComfort Ultra Earbuds (2nd Gen)"),
    model(0x4064, "QuietComfort Earbuds II"),
    model(0x4066, "QuietComfort Ultra Headphones"),
    model(0x4068, "Ultra Open Earbuds"),
    model(0x4072, "QuietComfort Ultra Earbuds"),
    model(0x4075, "QuietComfort Headphones"),
    model(0x4082, "QuietComfort Ultra Headphones (2nd Gen)"),
    model(0x4083, "QuietComfort Headphones (2nd Gen)"),
    model(0x4085, "SoundLink Plus"),
    model(0xa211, "S1 Pro"),
    model(0xbc58, "SoundLink Micro 2"),
    model(0xbc59, "SoundLink Flex"),
    model(0xbc60, "SoundLink Flex (2nd Gen)"),
    model(0xbc61, "SoundLink Flex 2"),
    model(0xbc63, "SoundLink Flex SE 2"),
];

pub fn find(id: u16) -> Option<Model> {
    MODELS.iter().copied().find(|m| m.id == id)
}
