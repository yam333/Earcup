//! Packet framing.
//!
//! Every message is `[block, function, flags, length, payload...]`. The low
//! nibble of `flags` is the operator. There is no checksum and no sync marker,
//! so a reader has to walk the stream by its length bytes.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Op {
    /// Refused by every model without a Bose account, so this app never sends it.
    Set = 0,
    Get = 1,
    /// Write a value and get the new one back.
    SetGet = 2,
    Status = 3,
    Error = 4,
    Start = 5,
    Result = 6,
    /// The request was accepted and is still being carried out.
    Processing = 7,
}

impl Op {
    fn from_flags(flags: u8) -> Option<Op> {
        Some(match flags & 0x0f {
            0 => Op::Set,
            1 => Op::Get,
            2 => Op::SetGet,
            3 => Op::Status,
            4 => Op::Error,
            5 => Op::Start,
            6 => Op::Result,
            7 => Op::Processing,
            _ => return None,
        })
    }
}

/// Function block and function number, written `[1.7]` in protocol notes.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Address(pub u8, pub u8);

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}.{}]", self.0, self.1)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub address: Address,
    pub op: Op,
    pub payload: Vec<u8>,
}

impl Packet {
    pub fn new(address: Address, op: Op, payload: impl Into<Vec<u8>>) -> Packet {
        let payload = payload.into();
        assert!(payload.len() <= 255, "payload does not fit in one packet");
        Packet { address, op, payload }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + self.payload.len());
        out.extend([self.address.0, self.address.1, self.op as u8, self.payload.len() as u8]);
        out.extend(&self.payload);
        out
    }
}

/// Turns a byte stream back into packets, however the bytes were chunked.
#[derive(Debug, Default)]
pub struct Decoder {
    pending: Vec<u8>,
}

impl Decoder {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Packet> {
        self.pending.extend_from_slice(bytes);
        let mut packets = Vec::new();
        let mut at = 0;
        while let Some(header) = self.pending.get(at..at + 4) {
            let Some(op) = Op::from_flags(header[2]) else {
                // Not a header, so the position in the stream is lost. Drop
                // what is buffered and pick up again at the next read.
                self.pending.clear();
                return packets;
            };
            let address = Address(header[0], header[1]);
            let end = at + 4 + header[3] as usize;
            let Some(payload) = self.pending.get(at + 4..end) else { break };
            packets.push(Packet { address, op, payload: payload.to_vec() });
            at = end;
        }
        self.pending.drain(..at);
        packets
    }
}

/// Why the headphones turned a request down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// This model does not have the feature.
    Unsupported,
    /// The feature exists but this firmware only accepts it from the Bose app.
    Locked,
    /// Not possible at the moment, for example because the headphones are busy.
    NotNow,
    Other(u8),
}

impl Refusal {
    pub fn from_payload(payload: &[u8]) -> Refusal {
        match payload.first().copied().unwrap_or(0) {
            3 | 4 => Refusal::Unsupported,
            5 => Refusal::Locked,
            7..=12 | 15 => Refusal::NotNow,
            code => Refusal::Other(code),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_mode_switch() {
        let packet = Packet::new(Address(31, 3), Op::Start, [1, 0]);
        assert_eq!(packet.encode(), [0x1f, 0x03, 0x05, 0x02, 0x01, 0x00]);
    }

    #[test]
    fn splits_packets_that_arrive_together() {
        let mut decoder = Decoder::default();
        let packets = decoder.push(&[2, 2, 3, 4, 0x3c, 0xff, 0xff, 0, 31, 3, 3, 1, 1]);
        assert_eq!(packets.len(), 2);
        assert_eq!(packets[0].payload, [0x3c, 0xff, 0xff, 0]);
        assert_eq!(packets[1].address, Address(31, 3));
    }

    #[test]
    fn joins_a_packet_that_arrives_in_pieces() {
        let bytes = Packet::new(Address(0, 5), Op::Status, *b"1.6.7+g6ebabd2").encode();
        for cut in 0..bytes.len() {
            let mut decoder = Decoder::default();
            let mut packets = decoder.push(&bytes[..cut]);
            assert!(packets.is_empty());
            packets.extend(decoder.push(&bytes[cut..]));
            assert_eq!(packets.len(), 1, "cut at {cut}");
            assert_eq!(packets[0].payload, b"1.6.7+g6ebabd2");
        }
    }

    #[test]
    fn recovers_after_garbage() {
        let mut decoder = Decoder::default();
        assert!(decoder.push(&[0xff, 0x55, 0x0e, 0x00, 0xee, 0x10]).is_empty());
        assert_eq!(decoder.push(&[31, 3, 3, 1, 2]).len(), 1);
    }

    #[test]
    fn ignores_device_and_port_bits() {
        let packets = Decoder::default().push(&[5, 5, 0b1001_0011, 1, 9]);
        assert_eq!(packets[0].op, Op::Status);
    }

    #[test]
    fn sorts_error_codes() {
        assert_eq!(Refusal::from_payload(&[4]), Refusal::Unsupported);
        assert_eq!(Refusal::from_payload(&[5]), Refusal::Locked);
        assert_eq!(Refusal::from_payload(&[12]), Refusal::NotNow);
        assert_eq!(Refusal::from_payload(&[6]), Refusal::Other(6));
        assert_eq!(Refusal::from_payload(&[]), Refusal::Other(0));
    }
}
