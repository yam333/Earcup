//! The worker that owns the connection. The window sends it commands and gets
//! back a copy of the state after every change. Nothing here touches the UI.

use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use bmap::mode::encode_favorites;
use bmap::settings::{NameProblem, Prompts, check_product_name, encode_auto_off, encode_eq};
use bmap::{Address, Decoder, Immersive, Live, Mode, Op, Packet, Refusal, at};

use crate::headset::{Headset, NoiseControl};

const LOOK_EVERY: Duration = Duration::from_secs(2);
const ANSWER_WITHIN: Duration = Duration::from_secs(2);
/// Connecting another device or recentering takes the headphones a while.
const ACTION_WITHIN: Duration = Duration::from_secs(8);
const BATTERY_EVERY: Duration = Duration::from_secs(60);
/// The headphones refuse a new connection right after the last one closed, and
/// Windows is slow to notice that they are gone.
const SETTLE: Duration = Duration::from_secs(10);

/// A paired Bose product, connected or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub address: u64,
    pub name: String,
    pub product: Option<u16>,
    pub connected: bool,
}

pub trait Link: Send {
    fn send(&mut self, bytes: &[u8]) -> io::Result<()>;
}

pub trait Radio: Send {
    fn find(&mut self) -> Vec<Found>;
    /// How many different ways there are to open the control channel.
    fn attempts(&self) -> usize;
    fn open(&mut self, device: &Found, attempt: usize, inbox: Inbox) -> io::Result<Box<dyn Link>>;
}

pub enum Event {
    Ui(Command),
    Received(u64, Vec<u8>),
    Closed(u64),
}

/// Lets a link deliver events, marked so that a closed link's last words are
/// not taken for the next one's.
#[derive(Clone)]
pub struct Inbox {
    pub link: u64,
    events: Sender<Event>,
}

impl Inbox {
    /// False once there is nobody left to read it.
    pub fn send(&self, event: Event) -> bool {
        self.events.send(event).is_ok()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Connect to this product, even if Windows is not connected to it.
    Connect(u64),
    /// Let go of the current product and show the list.
    Release,
    SelectMode(u8),
    SetFavorite(u8, bool),
    SaveMode(Mode),
    CreateMode,
    DeleteMode(u8),
    RememberMode(bool),
    /// 0 cancels the most, 10 lets everything in.
    SetOpenness(u8),
    SetCancelling(bool),
    SetWindBlock(bool),
    SetNoiseSwitch(u8),
    SetImmersive(Immersive),
    Recenter,
    SetEq(u8, i8),
    SetVolume(u8),
    SetShortcut(u8),
    SetSelfVoice(u8),
    SetAutoOff(u16),
    SetAutoPause(bool),
    SetAutoAnswer(bool),
    SetPrompts(Prompts),
    SetMultipoint(bool),
    ConnectDevice([u8; 6]),
    DisconnectDevice([u8; 6]),
    ForgetDevice([u8; 6]),
    StartPairing,
    Rename(String),
    PowerOff,
    /// The window has closed. What was asked before this is still carried out.
    Quit,
}

impl Command {
    /// True if carrying out `later` makes this one pointless. Dragging a
    /// slider produces far more values than the headphones can take.
    fn replaced_by(&self, later: &Command) -> bool {
        use Command::*;
        match (self, later) {
            (SetEq(a, _), SetEq(b, _)) => a == b,
            (SaveMode(a), SaveMode(b)) => a.index == b.index,
            (SetVolume(_), SetVolume(_)) | (SetOpenness(_), SetOpenness(_)) => true,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    /// Nothing from Bose is paired with this PC, or nothing is in reach.
    Idle(Vec<Found>),
    Connecting(String),
    /// The connection just ended, but Windows still sees them.
    Lost(Vec<Found>),
    /// Connected to Windows, but the control channel would not open.
    Blocked(Vec<Found>),
    Ready,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// Every paired Bose product, sent when one of them has connected.
    Products(Vec<Found>),
    Phase(Phase),
    Headset(Box<Headset>),
    Notice(String),
    /// A mode was just made and wants to be edited.
    Created(u8),
}

#[derive(Debug)]
enum Trouble {
    Refused(Refusal),
    NoAnswer,
    Gone,
}

pub struct Session {
    radio: Box<dyn Radio>,
    events: Receiver<Event>,
    inbox: Inbox,
    publish: Box<dyn FnMut(Update) + Send>,

    waiting: VecDeque<Command>,
    link: Option<Box<dyn Link>>,
    decoder: Decoder,
    headset: Headset,
    /// What the window was last given.
    shown: Headset,
    devices_changed: bool,
    /// Switched with the button or from a phone.
    mode_changed: bool,
    /// Set after a connection ends: do not go straight back to this product.
    leave_alone: Option<(u64, Instant)>,
    /// Something else was using this product. Trying it again now and then is
    /// not worth changing the screen for.
    busy: Option<u64>,
    /// The user asked for the list, so do not connect without being told to.
    released: bool,
    /// The user pressed Connect, and wants to hear it if that fails.
    asked: bool,
    quitting: bool,
}

impl Session {
    pub fn new(
        radio: Box<dyn Radio>,
        (sender, events): (Sender<Event>, Receiver<Event>),
        publish: impl FnMut(Update) + Send + 'static,
    ) -> Session {
        Session {
            radio,
            events,
            inbox: Inbox { link: 0, events: sender },
            publish: Box::new(publish),
            waiting: VecDeque::new(),
            link: None,
            decoder: Decoder::default(),
            headset: Headset::default(),
            shown: Headset::default(),
            devices_changed: false,
            mode_changed: false,
            leave_alone: None,
            busy: None,
            released: false,
            asked: false,
            quitting: false,
        }
    }

    /// Runs until it is told to quit.
    pub fn run(mut self) {
        while let Some((device, found)) = self.choose() {
            if self.busy != Some(device.address) {
                self.tell(Update::Phase(Phase::Connecting(device.name.clone())));
            }
            self.busy = None;
            let asked = std::mem::take(&mut self.asked);
            if self.open(&device) {
                self.tell(Update::Products(found));
                self.tell(Update::Phase(Phase::Ready));
                self.talk();
                if self.quitting {
                    return;
                }
                let found = self.radio.find();
                let lost = in_reach(&found, device.address) && !self.released;
                self.tell(Update::Phase(if lost { Phase::Lost(found) } else { Phase::Idle(found) }));
            } else {
                let found = self.radio.find();
                let in_reach = in_reach(&found, device.address);
                if in_reach && !device.connected {
                    // They came on while this was still trying to reach them.
                    self.link = None;
                    continue;
                }
                self.busy = in_reach.then_some(device.address);
                self.tell(Update::Phase(if in_reach { Phase::Blocked(found) } else { Phase::Idle(found) }));
                if asked && !in_reach {
                    let name = &device.name;
                    self.tell(Update::Notice(format!("{name} didn't answer. Make sure it's switched on and nearby.")));
                }
            }
            self.link = None;
            self.leave_alone = Some((device.address, Instant::now()));
        }
    }

    fn tell(&mut self, update: Update) {
        (self.publish)(update);
    }

    /// Waits until there is a product to connect to. Also returns the others.
    fn choose(&mut self) -> Option<(Found, Vec<Found>)> {
        let mut shown = None;
        loop {
            let found = self.radio.find();
            if let Some((address, since)) = self.leave_alone
                && (!in_reach(&found, address) || since.elapsed() > SETTLE)
            {
                self.leave_alone = None;
            }
            let resting = self.leave_alone.map(|(address, _)| address);
            let ready = found.iter().find(|f| f.connected && Some(f.address) != resting);
            if let Some(device) = ready.filter(|_| !self.released).cloned() {
                return Some((device, found));
            }
            // While waiting to retry, whatever is on screen still holds.
            if resting.is_none() || self.released {
                if shown.as_ref() != Some(&found) {
                    self.tell(Update::Phase(Phase::Idle(found.clone())));
                }
                shown = Some(found.clone());
            }
            match self.events.recv_timeout(LOOK_EVERY) {
                Ok(Event::Ui(Command::Connect(address))) => {
                    if let Some(device) = found.iter().find(|f| f.address == address).cloned() {
                        self.released = false;
                        self.leave_alone = None;
                        self.busy = None;
                        self.asked = true;
                        return Some((device, found));
                    }
                }
                Ok(Event::Ui(Command::Quit)) => return None,
                _ => {}
            }
        }
    }

    /// Finds the channel that answers, then reads everything.
    fn open(&mut self, device: &Found) -> bool {
        for attempt in 0..self.radio.attempts() {
            self.link = None;
            self.inbox.link += 1;
            self.decoder = Decoder::default();
            match self.radio.open(device, attempt, self.inbox.clone()) {
                Ok(link) => self.link = Some(link),
                // Out of reach. Another channel would only time out again.
                Err(error) if error.kind() == io::ErrorKind::TimedOut => return false,
                Err(_) => continue,
            }
            if self.ask(at::PROTOCOL_VERSION).is_ok() {
                return self.load().is_ok();
            }
        }
        false
    }

    fn load(&mut self) -> Result<(), Trouble> {
        self.headset = Headset::default();
        self.waiting.retain(|command| *command == Command::Quit);
        for &address in Headset::READS {
            self.optional(address, &[])?;
        }
        if self.headset.current_mode.is_some() || self.headset.mode_slots > 0 {
            let slots = if self.headset.mode_slots > 0 { self.headset.mode_slots } else { 11 };
            for index in 0..slots {
                if !self.optional(at::MODE, &[index])? {
                    break;
                }
            }
            self.optional(at::FAVORITES, &[])?;
        }
        self.load_devices()?;
        self.mode_changed = false;
        match self.request(bmap::subscribe()) {
            Err(Trouble::Gone) => return Err(Trouble::Gone),
            _ => self.show(),
        }
        Ok(())
    }

    fn load_devices(&mut self) -> Result<(), Trouble> {
        self.devices_changed = false;
        let list = match self.ask(at::PAIRED) {
            Ok(answer) => bmap::settings::parse_paired(&answer.payload),
            Err(Trouble::Gone) => return Err(Trouble::Gone),
            Err(_) => return Ok(()),
        };
        self.headset.paired.retain(|device| list.contains(&device.address));
        for address in list {
            self.optional(at::PAIRED_DEVICE, &address)?;
        }
        Ok(())
    }

    fn show(&mut self) {
        self.shown = self.headset.clone();
        let copy = Box::new(self.headset.clone());
        self.tell(Update::Headset(copy));
    }

    /// Handles commands and reports until the connection ends.
    fn talk(&mut self) {
        let mut battery_due = Instant::now() + BATTERY_EVERY;
        while !self.released && !self.quitting {
            let outcome = self.step(&mut battery_due);
            if self.headset != self.shown {
                self.show();
            }
            match outcome {
                Ok(()) => {}
                Err(Trouble::Gone) => return,
                Err(Trouble::Refused(refusal)) => {
                    self.tell(Update::Notice(
                        match refusal {
                            Refusal::Unsupported => "These headphones don't have that setting.",
                            Refusal::Locked => "These headphones only take that change from the Bose app.",
                            Refusal::NotNow => "The headphones can't do that right now. Try again in a moment.",
                            Refusal::Other(_) => "The headphones turned that change down.",
                        }
                        .to_owned(),
                    ));
                }
                Err(Trouble::NoAnswer) => {
                    self.tell(Update::Notice("The headphones didn't answer. Nothing was changed here.".to_owned()));
                }
            }
        }
    }

    /// Does the one thing that is most urgent, or waits for something to do.
    fn step(&mut self, battery_due: &mut Instant) -> Result<(), Trouble> {
        if let Some(command) = self.next_command()? {
            self.carry_out(command)
        } else if self.headset != self.shown {
            // Something came in just now. Show it before waiting for more.
            Ok(())
        } else if self.mode_changed {
            self.mode_changed = false;
            self.reread(&[at::IMMERSIVE, at::LIVE, at::NOISE_LEVEL])
        } else if self.devices_changed {
            self.load_devices()
        } else if Instant::now() >= *battery_due {
            *battery_due = Instant::now() + BATTERY_EVERY;
            self.optional(at::BATTERY, &[]).map(drop)
        } else {
            match self.events.recv_timeout(battery_due.saturating_duration_since(Instant::now())) {
                Ok(event) => self.take(event).map(drop),
                Err(_) => Ok(()),
            }
        }
    }

    /// The next thing to do, skipping values that were already overtaken.
    fn next_command(&mut self) -> Result<Option<Command>, Trouble> {
        while let Ok(event) = self.events.try_recv() {
            self.take(event)?;
        }
        let mut next = self.waiting.pop_front();
        while let (Some(command), Some(later)) = (&next, self.waiting.front())
            && command.replaced_by(later)
        {
            next = self.waiting.pop_front();
        }
        Ok(next)
    }

    /// Files one event and hands back the packets in it.
    fn take(&mut self, event: Event) -> Result<Vec<Packet>, Trouble> {
        match event {
            Event::Ui(command) => self.waiting.push_back(command),
            Event::Received(link, bytes) if link == self.inbox.link => {
                let packets = self.decoder.push(&bytes);
                for packet in &packets {
                    let mode = self.headset.current_mode;
                    self.headset.apply(packet);
                    self.mode_changed |= self.headset.current_mode != mode;
                    self.devices_changed |= packet.op == Op::Result
                        && matches!(packet.address, at::CONNECT | at::DISCONNECT | at::FORGET);
                }
                return Ok(packets);
            }
            Event::Closed(link) if link == self.inbox.link => {
                self.link = None;
                return Err(Trouble::Gone);
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    fn request(&mut self, packet: Packet) -> Result<Packet, Trouble> {
        let Some(link) = &mut self.link else { return Err(Trouble::Gone) };
        link.send(&packet.encode()).map_err(|_| Trouble::Gone)?;
        let within = if packet.op == Op::Start { ACTION_WITHIN } else { ANSWER_WITHIN };
        let deadline = Instant::now() + within;
        let mut accepted = None;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Ok(event) = self.events.recv_timeout(left) else { return accepted.ok_or(Trouble::NoAnswer) };
            for answer in self.take(event)? {
                if !answers(&answer, &packet) {
                    continue;
                }
                match answer.op {
                    Op::Error => return Err(Trouble::Refused(Refusal::from_payload(&answer.payload))),
                    // Some models never follow this up with a result.
                    Op::Processing => accepted = Some(answer),
                    _ => return Ok(answer),
                }
            }
        }
    }

    fn ask(&mut self, address: Address) -> Result<Packet, Trouble> {
        self.request(Packet::new(address, Op::Get, []))
    }

    /// Reads something this product may not have. True if it does.
    fn optional(&mut self, address: Address, payload: &[u8]) -> Result<bool, Trouble> {
        match self.request(Packet::new(address, Op::Get, payload)) {
            Ok(_) => Ok(true),
            Err(Trouble::Gone) => Err(Trouble::Gone),
            Err(_) => Ok(false),
        }
    }

    /// Shows the new value at once, then sends it. If the headphones turn it
    /// down, what they really have is read back.
    fn change(
        &mut self,
        address: Address,
        payload: impl Into<Vec<u8>>,
        expect: impl FnOnce(&mut Headset),
    ) -> Result<(), Trouble> {
        let payload = payload.into();
        let key: &[u8] = if address == at::MODE { &payload[..1] } else { &[] };
        let key = key.to_vec();
        expect(&mut self.headset);
        self.show();
        let result = self.request(Packet::new(address, Op::SetGet, payload));
        match result {
            Ok(_) => Ok(()),
            Err(Trouble::Gone) => Err(Trouble::Gone),
            Err(trouble) => {
                self.optional(address, &key)?;
                Err(trouble)
            }
        }
    }

    fn start(&mut self, address: Address, payload: impl Into<Vec<u8>>) -> Result<(), Trouble> {
        self.request(Packet::new(address, Op::Start, payload)).map(drop)
    }

    fn change_live(&mut self, edit: impl FnOnce(&mut Live)) -> Result<(), Trouble> {
        let Some(mut live) = self.headset.live else { return Ok(()) };
        edit(&mut live);
        self.change(at::LIVE, live.encode(), |h| h.live = Some(live))
    }

    fn change_level(&mut self, step: u8, on: bool) -> Result<(), Trouble> {
        self.change(at::NOISE_LEVEL, [step, on as u8], |h| {
            if let Some(level) = &mut h.noise_level {
                (level.step, level.on) = (step, on);
            }
        })
    }

    fn select_mode(&mut self, index: u8) -> Result<(), Trouble> {
        let before = (self.headset.current_mode, self.headset.adjusted);
        (self.headset.current_mode, self.headset.adjusted) = (Some(index), false);
        self.show();
        if let Err(trouble) = self.start(at::CURRENT_MODE, [index, 0]) {
            (self.headset.current_mode, self.headset.adjusted) = before;
            return Err(trouble);
        }
        self.reread(&[at::IMMERSIVE, at::LIVE, at::NOISE_LEVEL])
    }

    /// Reads settings that changed as a side effect of something else.
    fn reread(&mut self, addresses: &[Address]) -> Result<(), Trouble> {
        for &address in addresses {
            let known = match address {
                at::IMMERSIVE => self.headset.immersive.is_some(),
                at::LIVE => self.headset.live.is_some(),
                at::NOISE_LEVEL => self.headset.noise_level.is_some(),
                _ => true,
            };
            if known {
                self.optional(address, &[])?;
            }
        }
        Ok(())
    }

    fn carry_out(&mut self, command: Command) -> Result<(), Trouble> {
        match command {
            // Only meaningful while the list is showing.
            Command::Connect(_) => Ok(()),
            Command::Release => {
                self.released = true;
                Ok(())
            }
            Command::Quit => {
                self.quitting = true;
                Ok(())
            }

            Command::SelectMode(index) => self.select_mode(index),
            Command::SetFavorite(index, on) => {
                let mut favorites: Vec<u8> =
                    self.headset.listed_modes().filter(|m| m.favorite).map(|m| m.index).collect();
                favorites.retain(|&f| f != index);
                if on {
                    favorites.push(index);
                }
                if favorites.len() < self.headset.min_favorites as usize {
                    let least = self.headset.min_favorites;
                    self.tell(Update::Notice(format!("At least {least} modes have to stay ticked.")));
                    return Ok(());
                }
                let payload = encode_favorites(self.headset.mode_slots, &favorites);
                self.change(at::FAVORITES, payload, |h| {
                    h.modes.iter_mut().for_each(|m| m.favorite = favorites.contains(&m.index))
                })
            }
            Command::SaveMode(mode) => {
                let index = mode.index;
                self.change(at::MODE, mode.encode(), |h| {
                    if let Some(stored) = h.modes.iter_mut().find(|m| m.index == index) {
                        *stored = mode;
                    }
                })?;
                if self.headset.current_mode == Some(index) {
                    self.reread(&[at::CURRENT_MODE, at::IMMERSIVE, at::LIVE])?;
                }
                Ok(())
            }
            Command::CreateMode => {
                let Some(slot) = self.headset.free_slot() else { return Ok(()) };
                let mut mode = slot.clone();
                let taken: Vec<String> = self.headset.listed_modes().map(|m| m.name.to_lowercase()).collect();
                let name = ["Focus", "Commute", "Work", "Home", "Music", "Walk", "Relax", "Flight"]
                    .into_iter()
                    .find(|name| !taken.contains(&name.to_lowercase()));
                mode.rename(name.unwrap_or("New mode"));
                (mode.openness, mode.immersive, mode.wind_block) = (0, Immersive::Off, false);
                mode.cancelling = mode.cancelling.map(|_| true);
                let index = mode.index;
                self.change(at::MODE, mode.encode(), |_| {})?;
                self.optional(at::FAVORITES, &[])?;
                // The editor reads the mode, so it has to arrive first.
                self.show();
                self.tell(Update::Created(index));
                Ok(())
            }
            Command::DeleteMode(index) => {
                if self.headset.current_mode == Some(index) {
                    self.select_mode(0)?;
                }
                let result = self.start(at::DELETE_MODE, [index]);
                self.optional(at::MODE, &[index])?;
                self.optional(at::FAVORITES, &[])?;
                // The next mode in this slot should not find itself ticked.
                let h = &self.headset;
                let rest: Vec<u8> = h.listed_modes().filter(|m| m.favorite).map(|m| m.index).collect();
                let still = h.modes.iter().any(|m| m.index == index && m.favorite) && !rest.contains(&index);
                if still && rest.len() >= h.min_favorites as usize {
                    let payload = encode_favorites(h.mode_slots, &rest);
                    let unticked = self.change(at::FAVORITES, payload, |h| {
                        h.modes.iter_mut().for_each(|m| m.favorite = rest.contains(&m.index))
                    });
                    if let Err(Trouble::Gone) = unticked {
                        return Err(Trouble::Gone);
                    }
                }
                result
            }
            Command::RememberMode(on) => {
                self.change(at::REMEMBER_MODE, [on as u8], |h| h.remember_mode = Some(on))
            }

            Command::SetOpenness(openness) => match self.headset.noise_control() {
                Some(NoiseControl::Live) => self.change_live(|live| live.openness = openness),
                Some(NoiseControl::Level) => {
                    let steps = self.headset.noise_level.map_or(11, |level| level.steps);
                    self.change_level((openness as u16 * (steps as u16 - 1) / 10) as u8, true)
                }
                _ => Ok(()),
            },
            Command::SetCancelling(on) => match self.headset.noise_control() {
                Some(NoiseControl::Live) => self.change_live(|live| {
                    // Wind Block is full noise cancelling, so it can't stay.
                    (live.cancelling, live.wind_block) = (on, on && live.wind_block)
                }),
                Some(NoiseControl::Level) => {
                    let step = self.headset.noise_level.map_or(0, |level| level.step);
                    self.change_level(step, on)?;
                    // Switching on recalls a stored level instead of this one,
                    // so the level is sent again.
                    if on { self.change_level(step, on) } else { Ok(()) }
                }
                _ => Ok(()),
            },
            Command::SetWindBlock(on) => self.change_live(|live| {
                (live.cancelling, live.wind_block) = (on || live.cancelling, on)
            }),
            Command::SetNoiseSwitch(value) => {
                self.change(at::NOISE_SWITCH, [value], |h| h.noise_switch = Some(value))
            }
            Command::SetImmersive(kind) if self.headset.immersive.is_some() => {
                self.change(at::IMMERSIVE, [kind as u8], |h| h.immersive = Some(kind))?;
                self.reread(&[at::CURRENT_MODE])
            }
            Command::SetImmersive(kind) => self.change_live(|live| live.immersive = kind),
            Command::Recenter => {
                self.start(at::RECENTER, [])?;
                self.tell(Update::Notice("Front is now where you're facing.".to_owned()));
                Ok(())
            }

            Command::SetEq(band, value) => self.change(at::EQ, encode_eq(band, value), |h| {
                if let Some(band) = h.eq.iter_mut().find(|b| b.id == band) {
                    band.value = value;
                }
            }),
            Command::SetVolume(level) => self.change(at::VOLUME, [level], |h| {
                if let Some(volume) = &mut h.volume {
                    volume.level = level;
                }
            }),
            Command::SetShortcut(action) => {
                let Some(shortcut) = &self.headset.shortcut else { return Ok(()) };
                let payload = [shortcut.button, shortcut.gesture, action];
                self.change(at::SHORTCUT, payload, |h| {
                    if let Some(shortcut) = &mut h.shortcut {
                        shortcut.action = action;
                    }
                })
            }
            Command::SetSelfVoice(level) => self.change(at::SELF_VOICE, [1, level], |h| {
                if let Some(voice) = &mut h.self_voice {
                    voice.level = level;
                }
            }),
            Command::SetAutoOff(minutes) => {
                self.change(at::AUTO_OFF, encode_auto_off(minutes), |h| h.auto_off = Some(minutes))
            }
            Command::SetAutoPause(on) => self.change(at::AUTO_PAUSE, [on as u8], |h| h.auto_pause = Some(on)),
            Command::SetAutoAnswer(on) => {
                self.change(at::AUTO_ANSWER, [on as u8], |h| h.auto_answer = Some(on))
            }
            Command::SetPrompts(prompts) => {
                self.change(at::PROMPTS, prompts.encode(), |h| h.prompts = Some(prompts))
            }

            Command::SetMultipoint(on) => {
                self.change(at::MULTIPOINT, [on as u8], |h| {
                    if let Some(multipoint) = &mut h.multipoint {
                        multipoint.on = on;
                    }
                })?;
                self.devices_changed = true;
                Ok(())
            }
            Command::ConnectDevice(address) => {
                if let Some(device) = self.headset.paired.iter().find(|d| d.address == address) {
                    // This can take them several seconds.
                    let text = format!("Connecting to {}.", device.name);
                    self.tell(Update::Notice(text));
                }
                let mut payload = vec![0];
                payload.extend(address);
                self.device_action(at::CONNECT, payload)?;
                if let Some(device) = self.headset.paired.iter().find(|d| d.address == address && !d.connected) {
                    let name = &device.name;
                    let text = format!("{name} didn't connect. Make sure it's switched on and nearby.");
                    self.tell(Update::Notice(text));
                }
                Ok(())
            }
            Command::DisconnectDevice(address) => self.device_action(at::DISCONNECT, address.to_vec()),
            Command::ForgetDevice(address) => self.device_action(at::FORGET, address.to_vec()),
            Command::StartPairing => {
                self.start(at::PAIRING, [1])?;
                self.tell(Update::Notice(
                    "Pairing is on. Pick the headphones on the other device.".to_owned(),
                ));
                Ok(())
            }

            Command::Rename(name) => match check_product_name(&name) {
                Ok(name) => {
                    let name = name.to_owned();
                    self.change(at::PRODUCT_NAME, name.as_bytes(), |h| h.name = name.clone())
                }
                Err(problem) => {
                    self.tell(Update::Notice(match problem {
                        NameProblem::Empty => "The name can't be empty.".to_owned(),
                        NameProblem::TooLong => "That name is too long.".to_owned(),
                        NameProblem::Symbol(c) => format!("The name can't have \u{201c}{c}\u{201d} in it."),
                    }));
                    Ok(())
                }
            },
            Command::PowerOff => match self.start(at::POWER, [0]) {
                // They often switch off before the answer gets out.
                Err(Trouble::NoAnswer) => Ok(()),
                other => other,
            },
        }
    }

    fn device_action(&mut self, address: Address, payload: Vec<u8>) -> Result<(), Trouble> {
        let result = self.start(address, payload);
        if !matches!(result, Err(Trouble::Gone)) {
            self.load_devices()?;
        }
        result
    }
}

fn in_reach(found: &[Found], address: u64) -> bool {
    found.iter().any(|f| f.address == address && f.connected)
}

/// All modes share one address, and so do all paired devices. A report about
/// another one can come in between.
fn answers(answer: &Packet, question: &Packet) -> bool {
    let key = match question.address {
        at::MODE => 1,
        at::PAIRED_DEVICE => 6,
        _ => 0,
    };
    answer.address == question.address
        && (answer.op != Op::Status || answer.payload.get(..key) == question.payload.get(..key))
}
