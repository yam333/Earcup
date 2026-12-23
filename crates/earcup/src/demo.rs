//! A stand-in for real headphones, run with `earcup --demo`. The starting
//! values are replies captured from products, or quoted in protocol notes.

use std::collections::HashMap;
use std::io;

use bmap::{Address, Decoder, Op, Packet, at};

use crate::session::{Event, Found, Inbox, Link, Radio};

pub struct DemoRadio {
    kind: String,
}

impl DemoRadio {
    pub fn new(kind: &str) -> DemoRadio {
        DemoRadio { kind: kind.to_owned() }
    }
}

impl Radio for DemoRadio {
    fn find(&mut self) -> Vec<Found> {
        let found = |address, name: &str, product, connected| Found {
            address,
            name: name.to_owned(),
            product: Some(product),
            connected,
        };
        match self.kind.as_str() {
            "nothing" => Vec::new(),
            "away" => vec![found(1, "Living room", 0x4066, false), found(2, "Flex", 0xbc59, false)],
            "two" => vec![found(1, "Living room", 0x4066, true), found(2, "Studio", 0x4066, false)],
            _ => vec![found(1, "Demo", 0x4066, true)],
        }
    }

    fn attempts(&self) -> usize {
        1
    }

    fn open(&mut self, _: &Found, _: usize, inbox: Inbox) -> io::Result<Box<dyn Link>> {
        if self.kind == "blocked" {
            return Err(io::ErrorKind::ConnectionRefused.into());
        }
        Ok(Box::new(Simulator { device: Device::new(&self.kind), decoder: Decoder::default(), inbox }))
    }
}

struct Simulator {
    device: Device,
    decoder: Decoder,
    inbox: Inbox,
}

impl Link for Simulator {
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        for packet in self.decoder.push(bytes) {
            let answer: Vec<u8> = self.device.answer(&packet).iter().flat_map(Packet::encode).collect();
            self.inbox.send(Event::Received(self.inbox.link, answer));
            if packet.address == at::POWER && packet.op == Op::Start {
                self.inbox.send(Event::Closed(self.inbox.link));
            }
        }
        Ok(())
    }
}

struct Device {
    values: HashMap<Address, Vec<u8>>,
    modes: Vec<Vec<u8>>,
    paired: Vec<Vec<u8>>,
}

fn stored_mode(head: [u8; 6], name: &str, tail: &[u8]) -> Vec<u8> {
    let mut out = head.to_vec();
    out.extend(name.as_bytes());
    out.resize(38, 0);
    out.extend(tail);
    out
}

impl Device {
    fn new(kind: &str) -> Device {
        let mut values = HashMap::from([
            (at::PROTOCOL_VERSION, b"1.2.0".to_vec()),
            (at::BATTERY, vec![60, 255, 255, 0]),
            (at::EQ, vec![0xf6, 10, 3, 0, 0xf6, 10, 0, 1, 0xf6, 10, 0xfe, 2]),
            (at::PROMPTS, vec![0xe1, 0, 1, 0x81, 0x5e, 1, 1]),
            (at::SELF_VOICE, vec![1, 2, 15]),
            (at::MULTIPOINT, vec![7]),
            (at::AUTO_OFF, vec![180, 0, 0]),
            (at::PAIRED, vec![3, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 3, 3, 3, 3, 3, 3]),
            (at::PAIRING, vec![0]),
            (at::POWER, vec![1]),
            (at::NOTIFY, vec![0, 0, 0, 0]),
        ]);
        let mut set = |entries: Vec<(Address, Vec<u8>)>| values.extend(entries);
        let paired = vec![
            b"\x01\x01\x01\x01\x01\x01\x03\x02\x03Desktop".to_vec(),
            b"\x02\x02\x02\x02\x02\x02\x01\x02\x03Phone".to_vec(),
            b"\x03\x03\x03\x03\x03\x03\x00\x02\x03Old laptop".to_vec(),
        ];
        let mut modes = Vec::new();
        match kind {
            "qc35" => set(vec![
                (at::PRODUCT_ID, vec![0x40, 0x20, 1]),
                (at::PRODUCT_NAME, b"\0Study".to_vec()),
                (at::FIRMWARE, b"4.8.1".to_vec()),
                (at::NOISE_SWITCH, vec![1, 11]),
                (at::SHORTCUT, vec![0x10, 4, 1, 7]),
                (at::EQ, Vec::new()),
            ]),
            "nc700" => set(vec![
                (at::PRODUCT_ID, vec![0x40, 0x24, 1]),
                (at::PRODUCT_NAME, b"\0NC 700".to_vec()),
                (at::FIRMWARE, b"1.8.2-11524+e0f7590".to_vec()),
                (at::NOISE_LEVEL, vec![11, 3, 1]),
                (at::SHORTCUT, vec![0x80, 5, 3, 0, 1, 0x20, 0x88]),
                (at::MULTIPOINT, vec![3]),
                (at::PROMPTS, vec![0x21, 0, 0, 0x81, 0x5e]),
            ]),
            "earbuds" => set(vec![
                (at::PRODUCT_ID, vec![0x40, 0x62, 1]),
                (at::PRODUCT_NAME, b"\0Running".to_vec()),
                (at::FIRMWARE, b"8.2.20".to_vec()),
                (at::BATTERY, vec![62, 255, 255, 1, 58, 255, 255, 2, 80, 255, 255, 3, 58, 255, 255, 4]),
                (at::LIVE, vec![2, 0, 0, 0, 1]),
            ]),
            _ => {}
        }
        if !matches!(kind, "qc35" | "nc700") {
            let second = matches!(kind, "ultra2" | "earbuds");
            let mut add = |head, name: &str, tail: [u8; 9]| {
                let mut tail = tail.to_vec();
                tail.extend(second.then_some(1));
                modes.push(stored_mode(head, name, &tail));
            };
            let own = if second { 0x1d } else { 0x0d };
            add([0, 0, 1, 0, 0, 1], "Quiet", [0; 9]);
            add([1, 0, 2, 0, 0, 1], "Aware", [0, 0, 0, 2, 10, 0, 0, 0, 0]);
            add([2, 0, 0x22, 0, 0, 0], "Immersion", [0, 0, 0, 0, 0, 0, 2, 0, 0]);
            add([3, 0, 13, 1, 1, 1], "Focus", [0, 0, 0, own, 0, 0, 1, 1, 0]);
            add([4, 0, 0, 1, 1, 0], "Night train", [0, 0, 0, own, 4, 0, 0, 1, 0]);
            for index in 5..10 {
                add([index, 0, 0, 1, 0, 0], "None", [0, 0, 0, own, 10, 0, 0, 1, 0]);
            }
            set(vec![
                (at::MODE_COUNT, vec![3, 7, 0, 0, 0, 0x1f, 2]),
                (at::CURRENT_MODE, vec![0]),
                (at::REMEMBER_MODE, vec![1]),
                (at::FAVORITES, vec![10, 0, 0x0b]),
                (at::NOISE_LEVEL, vec![11, 0, 3]),
                (at::VOLUME, vec![31, 14]),
                (at::SHORTCUT, vec![0x80, 9, 3, 0, 9, 0x40, 0x0a]),
                (at::AUTO_PAUSE, vec![1]),
                (at::AUTO_ANSWER, vec![0]),
                (at::SERIAL, b"000000X00000000AE".to_vec()),
            ]);
        }
        match kind {
            "" | "ultra" | "two" => set(vec![
                (at::PRODUCT_ID, vec![0x40, 0x66, 1]),
                (at::PRODUCT_NAME, b"\0Living room".to_vec()),
                (at::FIRMWARE, b"1.6.7+g6ebabd2".to_vec()),
                (at::IMMERSIVE, vec![0]),
                (at::RECENTER, vec![0; 98]),
            ]),
            "ultra2" => set(vec![
                (at::PRODUCT_ID, vec![0x40, 0x82, 1]),
                (at::PRODUCT_NAME, b"\0Studio".to_vec()),
                (at::FIRMWARE, b"8.2.20+g34cf029".to_vec()),
                (at::LIVE, vec![0, 0, 0, 0, 1]),
            ]),
            _ => {}
        }
        values.retain(|_, value| !value.is_empty());
        Device { values, modes, paired }
    }

    fn answer(&mut self, packet: &Packet) -> Vec<Packet> {
        let bytes = &packet.payload;
        let reply = |op, payload: Vec<u8>| Packet::new(packet.address, op, payload);
        let status = |payload: &Vec<u8>| vec![reply(Op::Status, payload.clone())];
        let refuse = |code| vec![reply(Op::Error, vec![code])];

        match (packet.address, packet.op) {
            (at::MODE, Op::Get) => match self.modes.get(bytes[0] as usize) {
                Some(mode) => status(mode),
                None => refuse(8),
            },
            (at::MODE, Op::SetGet) => {
                let Some(mode) = self.modes.get_mut(bytes[0] as usize) else { return refuse(8) };
                let extra = mode.len() - 47;
                if bytes.len() != 39 + extra {
                    return refuse(1);
                }
                mode[1..3].copy_from_slice(&bytes[1..3]);
                mode[6..38].copy_from_slice(&bytes[3..35]);
                mode[42..45].copy_from_slice(&bytes[35..38]);
                mode[46..].copy_from_slice(&bytes[38..]);
                mode[4] = mode[3];
                let (index, immersive) = (mode[0], mode[44]);
                let answer = status(mode);
                if self.values[&at::CURRENT_MODE][0] == index {
                    self.set_immersive(immersive);
                }
                answer
            }
            (at::DELETE_MODE, Op::Start) => {
                let mode = &mut self.modes[bytes[0] as usize];
                (mode[2], mode[4], mode[5]) = (0, 0, 0);
                mode[6..38].fill(0);
                mode[6..10].copy_from_slice(b"None");
                vec![reply(Op::Result, Vec::new())]
            }
            (at::CURRENT_MODE, Op::Start) => {
                let mode = self.modes[bytes[0] as usize].clone();
                self.values.insert(at::CURRENT_MODE, vec![bytes[0]]);
                self.values.insert(at::NOISE_LEVEL, vec![11, mode[42], 3]);
                if let Some(live) = self.values.get_mut(&at::LIVE) {
                    *live = vec![mode[42], 0, mode[44], mode[46], mode[47]];
                }
                self.set_immersive(mode[44]);
                vec![reply(Op::Result, vec![bytes[0]])]
            }
            (at::PAIRED_DEVICE, Op::Get) => match self.paired.iter().find(|d| d[..6] == bytes[..]) {
                Some(device) => status(device),
                None => refuse(7),
            },
            (at::CONNECT | at::DISCONNECT, Op::Start) => {
                let connect = packet.address == at::CONNECT;
                let target = &bytes[bytes.len() - 6..];
                if let Some(device) = self.paired.iter_mut().find(|d| d[..6] == *target) {
                    device[6] = device[6] & 2 | connect as u8;
                }
                vec![reply(Op::Processing, bytes.clone()), reply(Op::Result, target.to_vec())]
            }
            (at::FORGET, Op::Start) => {
                self.paired.retain(|d| d[..6] != bytes[..]);
                let list = std::iter::once(3).chain(self.paired.iter().flat_map(|d| d[..6].to_vec()));
                self.values.insert(at::PAIRED, list.collect());
                vec![reply(Op::Result, bytes.clone())]
            }
            (_, Op::Start) => vec![reply(Op::Result, vec![1])],
            (address, Op::Get) => self.values.get(&address).map_or(refuse(4), status),
            (at::NOISE_LEVEL, Op::SetGet) if self.values.contains_key(&at::CURRENT_MODE) => refuse(5),
            (address, Op::SetGet) => {
                let Some(value) = self.values.get_mut(&address) else { return refuse(4) };
                match address {
                    at::EQ => value[bytes[1] as usize * 4 + 2] = bytes[0],
                    at::VOLUME | at::NOISE_LEVEL => value[1] = bytes[0],
                    at::AUTO_OFF => *value = vec![bytes[0], 0, bytes.get(1).copied().unwrap_or(0)],
                    at::PRODUCT_NAME => *value = [&[0], bytes.as_slice()].concat(),
                    at::PROMPTS => {
                        value[0] = bytes[0];
                        if let (Some(last), Some(&say)) = (value.get_mut(6), bytes.get(1)) {
                            *last = say;
                        }
                    }
                    at::MULTIPOINT => value[0] = value[0] & 6 | bytes[0],
                    // The first byte only says which kind of list follows.
                    at::NOTIFY => value.copy_from_slice(&bytes[1..]),
                    _ => value[..bytes.len()].copy_from_slice(bytes),
                }
                if address == at::NOISE_LEVEL {
                    value[2] = value[2] & 2 | bytes[1];
                }
                status(value)
            }
            _ => refuse(5),
        }
    }

    fn set_immersive(&mut self, value: u8) {
        if let Some(stored) = self.values.get_mut(&at::IMMERSIVE) {
            *stored = vec![value];
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;
    use crate::headset::{Headset, NoiseControl};
    use crate::session::{Command, Phase, Session, Update};
    use bmap::Immersive;

    struct Rig {
        commands: mpsc::Sender<Event>,
        updates: mpsc::Receiver<Update>,
    }

    fn start(kind: &str) -> (Rig, Headset) {
        let (commands, updates) = watch(Box::new(DemoRadio::new(kind)));
        let rig = Rig { commands, updates };
        let headset = rig.settle();
        (rig, headset)
    }

    impl Rig {
        /// The state once nothing more is coming.
        fn settle(&self) -> Headset {
            let mut last = None;
            while let Ok(update) = self.updates.recv_timeout(Duration::from_millis(250)) {
                if let Update::Headset(headset) = update {
                    last = Some(*headset);
                }
            }
            last.expect("no state was published")
        }

        fn after(&self, command: Command) -> Headset {
            self.commands.send(Event::Ui(command)).unwrap();
            self.settle()
        }
    }

    #[test]
    fn reads_everything_after_connecting() {
        let (_, headset) = start("ultra");
        assert_eq!(headset.model_name, "QuietComfort Ultra Headphones");
        assert_eq!(headset.name, "Living room");
        assert_eq!(headset.charge(), Some(60));
        assert_eq!(headset.listed_modes().count(), 5);
        assert_eq!(headset.paired.len(), 3);
        assert_eq!(headset.auto_off, Some(180));
        assert!(headset.can_recenter && headset.can_pair && headset.can_power_off);
        assert_eq!(headset.noise_control(), None);
    }

    #[test]
    fn switches_modes_and_follows_the_side_effects() {
        let (rig, _) = start("ultra");
        let headset = rig.after(Command::SelectMode(3));
        assert_eq!(headset.current().unwrap().name, "Focus");
        assert_eq!(headset.immersive_now(), Some(Immersive::Still));
        assert_eq!(headset.openness(), Some(0));
        assert_eq!(rig.after(Command::SelectMode(1)).openness(), Some(10));
    }

    #[test]
    fn creates_edits_and_deletes_a_mode() {
        let (rig, _) = start("ultra");
        let headset = rig.after(Command::CreateMode);
        let mut mode = headset.mode(5).unwrap().clone();
        assert!(mode.in_use);
        assert_eq!(mode.name, "Commute", "Focus is taken");

        mode.rename("Ferry");
        mode.wind_block = true;
        let headset = rig.after(Command::SaveMode(mode));
        assert!(headset.mode(5).unwrap().wind_block);
        assert_eq!(headset.mode(5).unwrap().name, "Ferry");

        rig.after(Command::SelectMode(5));
        let headset = rig.after(Command::DeleteMode(5));
        assert!(headset.mode(5).unwrap().is_free_slot());
        assert_eq!(headset.current_mode, Some(0));
    }

    #[test]
    fn keeps_enough_favorites() {
        let (rig, _) = start("ultra");
        let names = |h: &Headset| h.listed_modes().filter(|m| m.favorite).map(|m| m.index).collect::<Vec<_>>();
        assert_eq!(names(&rig.after(Command::SetFavorite(3, false))), [0, 1]);
        // One would be too few.
        rig.commands.send(Event::Ui(Command::SetFavorite(1, false))).unwrap();
        assert_eq!(names(&rig.after(Command::SetFavorite(4, true))), [0, 1, 4]);
    }

    #[test]
    fn everyday_settings() {
        let (rig, _) = start("ultra");
        assert_eq!(rig.after(Command::SetEq(2, -9)).eq[2].value, -9);
        assert_eq!(rig.after(Command::SetVolume(20)).volume.unwrap().level, 20);
        assert_eq!(rig.after(Command::SetAutoOff(1440)).auto_off, Some(1440));
        assert_eq!(rig.after(Command::SetShortcut(19)).shortcut.unwrap().action, 19);
        assert_eq!(rig.after(Command::Rename("Sam's".into())).name, "Sam's");
        rig.commands.send(Event::Ui(Command::Rename("a/b".into()))).unwrap();
        let headset = rig.after(Command::SetSelfVoice(0));
        assert_eq!(headset.name, "Sam's", "a name with a slash is not sent");
        let mut prompts = headset.prompts.unwrap();
        (prompts.enabled, prompts.say_battery) = (false, Some(false));
        assert_eq!(rig.after(Command::SetPrompts(prompts.clone())).prompts, Some(prompts));
    }

    #[test]
    fn manages_paired_devices() {
        let (rig, _) = start("ultra");
        assert!(rig.after(Command::ConnectDevice([3; 6])).paired[2].connected);
        assert!(!rig.after(Command::DisconnectDevice([2; 6])).paired[1].connected);
        assert_eq!(rig.after(Command::ForgetDevice([3; 6])).paired.len(), 2);
    }

    #[test]
    fn other_models_offer_what_they_have() {
        let (rig, second) = start("ultra2");
        assert_eq!(second.noise_control(), Some(NoiseControl::Live));
        assert_eq!(rig.after(Command::SetImmersive(Immersive::Motion)).immersive_now(), Some(Immersive::Motion));
        assert_eq!(rig.after(Command::SetOpenness(6)).openness(), Some(6));

        let (rig, nc700) = start("nc700");
        assert_eq!(nc700.noise_control(), Some(NoiseControl::Level));
        assert_eq!(nc700.modes.len(), 0);
        assert_eq!(rig.after(Command::SetOpenness(8)).noise_level.unwrap().step, 8);
        assert!(!rig.after(Command::SetCancelling(false)).noise_level.unwrap().on);

        let (rig, qc35) = start("qc35");
        assert_eq!(qc35.noise_control(), Some(NoiseControl::Switch));
        assert!(qc35.eq.is_empty() && qc35.immersive_now().is_none());
        assert_eq!(rig.after(Command::SetNoiseSwitch(3)).noise_switch, Some(3));

        let (_, earbuds) = start("earbuds");
        assert_eq!(earbuds.battery.len(), 4);
        assert_eq!(earbuds.charge(), Some(58));
    }

    #[test]
    fn a_dragged_slider_ends_on_the_last_value() {
        let (rig, _) = start("ultra");
        for level in 0..=25 {
            rig.commands.send(Event::Ui(Command::SetVolume(level))).unwrap();
        }
        assert_eq!(rig.settle().volume.unwrap().level, 25);
    }

    #[test]
    fn says_when_the_channel_is_blocked() {
        let updates = watch(Box::new(DemoRadio::new("blocked"))).1;
        assert_eq!(updates.recv().unwrap(), Update::Phase(Phase::Connecting("Demo".into())));
        assert!(matches!(updates.recv().unwrap(), Update::Phase(Phase::Blocked(_))));
    }

    fn watch(radio: Box<dyn Radio>) -> (mpsc::Sender<Event>, mpsc::Receiver<Update>) {
        let (commands, events) = mpsc::channel();
        let (publish, updates) = mpsc::channel();
        let session = Session::new(radio, (commands.clone(), events), move |update| {
            let _ = publish.send(update);
        });
        std::thread::spawn(move || session.run());
        (commands, updates)
    }

    /// Headphones that a test can make say things on their own.
    struct Puppet {
        inner: DemoRadio,
        inbox: mpsc::Sender<Inbox>,
    }

    impl Radio for Puppet {
        fn find(&mut self) -> Vec<Found> {
            self.inner.find()
        }
        fn attempts(&self) -> usize {
            1
        }
        fn open(&mut self, device: &Found, attempt: usize, inbox: Inbox) -> io::Result<Box<dyn Link>> {
            self.inbox.send(inbox.clone()).unwrap();
            self.inner.open(device, attempt, inbox)
        }
    }

    fn puppet() -> (Inbox, mpsc::Receiver<Update>) {
        let (hand_over, inboxes) = mpsc::channel();
        let (_, updates) = watch(Box::new(Puppet { inner: DemoRadio::new("ultra"), inbox: hand_over }));
        let inbox = inboxes.recv().unwrap();
        while updates.recv_timeout(Duration::from_millis(250)).is_ok() {}
        (inbox, updates)
    }

    fn says(inbox: &Inbox, address: Address, payload: &[u8]) {
        let bytes = Packet::new(address, Op::Status, payload).encode();
        assert!(inbox.send(Event::Received(inbox.link, bytes)));
    }

    #[test]
    fn shows_every_change_made_on_the_headphones() {
        for _ in 0..10 {
            let (inbox, updates) = puppet();
            says(&inbox, at::VOLUME, &[31, 3]);
            says(&inbox, at::VOLUME, &[31, 4]);
            says(&inbox, at::AUTO_PAUSE, &[0]);
            let mut last = None;
            while let Ok(update) = updates.recv_timeout(Duration::from_millis(60)) {
                if let Update::Headset(headset) = update {
                    last = Some(headset);
                }
            }
            let last = last.expect("no state was published");
            assert_eq!((last.volume.unwrap().level, last.auto_pause), (4, Some(false)));
        }
    }

    #[test]
    fn notices_at_once_when_the_headphones_go() {
        for _ in 0..10 {
            let (inbox, updates) = puppet();
            // Something is often still said right before.
            says(&inbox, at::BATTERY, &[10, 255, 255, 0]);
            inbox.send(Event::Closed(inbox.link));
            let gone = std::iter::from_fn(|| updates.recv_timeout(Duration::from_secs(1)).ok())
                .any(|update| matches!(update, Update::Phase(Phase::Lost(_))));
            assert!(gone, "still shown as connected");
        }
    }

    #[test]
    fn a_mode_picked_elsewhere_brings_its_noise_level() {
        let (hand_over, inboxes) = mpsc::channel();
        let (commands, updates) = watch(Box::new(Puppet { inner: DemoRadio::new("earbuds"), inbox: hand_over }));
        let rig = Rig { commands, updates };
        let inbox = inboxes.recv().unwrap();
        rig.settle();
        // The level on screen is out of date the moment the mode changes.
        rig.after(Command::SetOpenness(9));
        says(&inbox, at::LIVE, &[3, 0, 0, 0, 1]);
        assert_eq!(rig.settle().openness(), Some(3));
        says(&inbox, at::CURRENT_MODE, &[1]);
        let headset = rig.settle();
        assert_eq!((headset.current_mode, headset.openness()), (Some(1), Some(9)));
    }

    /// Switched on while the PC is still waiting for them to answer.
    struct Late {
        inner: DemoRadio,
        tries: usize,
    }

    impl Radio for Late {
        fn find(&mut self) -> Vec<Found> {
            let mut found = self.inner.find();
            found[0].connected = self.tries > 0;
            found
        }
        fn attempts(&self) -> usize {
            1
        }
        fn open(&mut self, device: &Found, attempt: usize, inbox: Inbox) -> io::Result<Box<dyn Link>> {
            self.tries += 1;
            if self.tries == 1 {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.inner.open(device, attempt, inbox)
        }
    }

    #[test]
    fn headphones_that_come_on_late_are_not_called_busy() {
        let (commands, updates) = watch(Box::new(Late { inner: DemoRadio::new("ultra"), tries: 0 }));
        commands.send(Event::Ui(Command::Connect(1))).unwrap();
        let seen: Vec<Update> = std::iter::from_fn(|| updates.recv_timeout(Duration::from_secs(1)).ok()).collect();
        assert!(seen.contains(&Update::Phase(Phase::Ready)));
        assert!(!seen.iter().any(|update| matches!(update, Update::Phase(Phase::Blocked(_)) | Update::Notice(_))));
    }

    #[test]
    fn a_new_mode_does_not_inherit_a_tick() {
        let (rig, _) = start("ultra");
        let custom = rig.after(Command::SetFavorite(4, true)).modes[4].clone();
        assert!(custom.favorite && custom.custom);
        rig.after(Command::DeleteMode(4));
        let headset = rig.after(Command::CreateMode);
        assert!(headset.modes[4].custom && !headset.modes[4].name.is_empty() && !headset.modes[4].favorite);
        // Deleting another one reads the ticks back from the headphones.
        assert!(!rig.after(Command::DeleteMode(3)).modes[4].favorite);
    }

    #[test]
    fn says_when_they_do_not_answer() {
        struct Off(DemoRadio);
        impl Radio for Off {
            fn find(&mut self) -> Vec<Found> {
                self.0.find()
            }
            fn attempts(&self) -> usize {
                1
            }
            fn open(&mut self, _: &Found, _: usize, _: Inbox) -> io::Result<Box<dyn Link>> {
                Err(io::ErrorKind::TimedOut.into())
            }
        }
        let (commands, updates) = watch(Box::new(Off(DemoRadio::new("away"))));
        commands.send(Event::Ui(Command::Connect(1))).unwrap();
        let mut seen = std::iter::from_fn(|| updates.recv_timeout(Duration::from_secs(1)).ok());
        assert!(seen.any(|update| matches!(update, Update::Notice(text) if text.starts_with("Living room"))));
    }

    #[test]
    fn wind_block_and_noise_cancelling_go_together() {
        let (rig, _) = start("earbuds");
        rig.after(Command::SetCancelling(false));
        let live = rig.after(Command::SetWindBlock(true)).live.unwrap();
        assert!(live.wind_block && live.cancelling);
        let headset = rig.after(Command::SetCancelling(false));
        assert!(!headset.live.unwrap().wind_block);
        assert_eq!(headset.openness(), Some(7));
    }

    #[test]
    fn finishes_what_was_asked_before_quitting() {
        let (rig, _) = start("ultra");
        for command in [Command::SetVolume(9), Command::Rename("Attic".into()), Command::Quit] {
            rig.commands.send(Event::Ui(command)).unwrap();
        }
        let headset = rig.settle();
        assert_eq!((headset.volume.unwrap().level, headset.name.as_str()), (9, "Attic"));
        let gone = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            rig.updates.try_recv() == Err(mpsc::TryRecvError::Disconnected)
        });
        assert!(gone, "the worker is still running");
    }

    #[test]
    fn a_report_about_another_mode_is_not_the_answer() {
        let (hand_over, inboxes) = mpsc::channel();
        let (commands, updates) = watch(Box::new(Puppet { inner: DemoRadio::new("ultra"), inbox: hand_over }));
        let inbox = inboxes.recv().unwrap();
        let aware = stored_mode([1, 0, 2, 0, 0, 1], "Aware", &[0, 0, 0, 2, 10, 0, 0, 0, 0]);
        for _ in 0..3 {
            says(&inbox, at::MODE, &aware);
        }
        let rig = Rig { commands, updates };
        assert_eq!(rig.settle().listed_modes().count(), 5);
    }

    #[test]
    fn nonsense_does_no_harm() {
        let mut seed = 1u32;
        let mut random = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        let mut headset = Headset::default();
        let mut decoder = Decoder::default();
        for _ in 0..200_000 {
            let address = Headset::READS[random() as usize % Headset::READS.len()];
            let address = if random() < 40 { at::MODE } else { address };
            let payload: Vec<u8> = (0..random() % 60).map(|_| random()).collect();
            let mut bytes = Packet::new(address, Op::Status, payload).encode();
            if random() < 8 {
                bytes.truncate(random() as usize % bytes.len());
            }
            for packet in decoder.push(&bytes) {
                headset.apply(&packet);
            }
            let _ = (headset.openness(), headset.charge(), headset.current(), headset.immersive_now());
            assert!(headset.openness().is_none_or(|level| level <= 10));
        }
    }
}
