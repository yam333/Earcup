//! Puts the state into words and list positions for the window, and turns
//! clicks back into commands.

use std::cell::RefCell;
use std::rc::Rc;

use bmap::mode::{SPOKEN_NAMES, prompt_for};
use bmap::settings::{Part, action_name, language_name};
use bmap::{Immersive, Mode};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::headset::{Headset, NoiseControl};
use crate::session::{Command, Found, Phase, Update};

pub mod ui {
    slint::include_modules!();
}
pub use ui::{App, Ink};

const AUTO_OFFS: [u16; 7] = [5, 20, 40, 60, 180, 1440, 0];
/// Positions of Off, Low, Medium, High in the headphones' own numbering.
const SELF_VOICE: [u8; 4] = [0, 3, 2, 1];
/// The same for Off, Low, High on the QuietComfort 35.
const NOISE_SWITCH: [u8; 3] = [0, 3, 1];
/// The grey sheet in `theme.slint`, after the eight colored ones.
const BLANK_SHEET: i32 = 8;
/// Products the app has been tried on.
const TESTED: [u16; 1] = [0x4066];

struct Lists {
    products: Rc<VecModel<ui::Product>>,
    cells: Rc<VecModel<ui::Cell>>,
    modes: Rc<VecModel<ui::ModeRow>>,
    bands: Rc<VecModel<ui::Band>>,
    devices: Rc<VecModel<ui::Device>>,
    shortcuts: Rc<VecModel<SharedString>>,
    auto_offs: Rc<VecModel<SharedString>>,
    languages: Rc<VecModel<SharedString>>,
}

pub struct View {
    app: App,
    lists: Lists,
    headset: Rc<RefCell<Headset>>,
    products: Rc<RefCell<Vec<Found>>>,
}

impl View {
    pub fn new(app: App, send: impl Fn(Command) + 'static) -> View {
        let lists = Lists {
            products: Rc::default(),
            cells: Rc::default(),
            modes: Rc::default(),
            bands: Rc::default(),
            devices: Rc::default(),
            shortcuts: Rc::default(),
            auto_offs: Rc::default(),
            languages: Rc::default(),
        };
        let out = app.global::<ui::Headset>();
        out.set_products(ModelRc::from(lists.products.clone()));
        out.set_cells(ModelRc::from(lists.cells.clone()));
        out.set_modes(ModelRc::from(lists.modes.clone()));
        out.set_bands(ModelRc::from(lists.bands.clone()));
        out.set_devices(ModelRc::from(lists.devices.clone()));
        out.set_shortcuts(ModelRc::from(lists.shortcuts.clone()));
        out.set_auto_offs(ModelRc::from(lists.auto_offs.clone()));
        out.set_languages(ModelRc::from(lists.languages.clone()));
        let spoken: Vec<SharedString> = pickable_names().map(SharedString::from).collect();
        out.set_spoken_names(ModelRc::from(Rc::new(VecModel::from(spoken))));

        let view = View { app, lists, headset: Rc::default(), products: Rc::default() };
        view.connect_callbacks(Rc::new(send));
        view
    }

    pub fn update(&self, update: Update) {
        let out = self.app.global::<ui::Headset>();
        match update {
            Update::Products(found) => self.show_products(found),
            Update::Phase(phase) => {
                if phase != Phase::Ready {
                    self.app.global::<Ink>().set_sheet(BLANK_SHEET);
                    self.app.set_editing(-1);
                    // The list of headphones can change under a message that is still true.
                    if out.get_phase() == ui::Phase::Ready || matches!(phase, Phase::Connecting(_)) {
                        self.app.invoke_show_notice("".into());
                    }
                }
                out.set_phase(match &phase {
                    Phase::Idle(_) => ui::Phase::Idle,
                    Phase::Connecting(_) => ui::Phase::Connecting,
                    Phase::Lost(_) => ui::Phase::Lost,
                    Phase::Blocked(_) => ui::Phase::Blocked,
                    Phase::Ready => ui::Phase::Ready,
                });
                match phase {
                    Phase::Idle(found) | Phase::Lost(found) => self.show_products(found),
                    Phase::Blocked(mut found) => {
                        found.retain(|f| f.connected);
                        self.show_products(found);
                    }
                    Phase::Connecting(name) => out.set_connecting_to(name.into()),
                    Phase::Ready => {}
                }
            }
            Update::Headset(headset) => self.show(*headset),
            Update::Notice(text) => self.app.invoke_show_notice(text.into()),
            Update::Created(index) => {
                self.app.set_page(0);
                self.app.set_editing(index.into());
            }
        }
    }

    fn show_products(&self, found: Vec<Found>) {
        let rows = found.iter().enumerate().map(|(index, f)| ui::Product {
            index: index as i32,
            name: f.name.as_str().into(),
            model: f.product.and_then(bmap::model::find).map_or("Bose", |m| m.name).into(),
            connected: f.connected,
        });
        sync(&self.lists.products, rows.collect());
        *self.products.borrow_mut() = found;
    }

    fn show(&self, h: Headset) {
        let out = self.app.global::<ui::Headset>();
        out.set_name(h.name.as_str().into());
        out.set_model(h.model_name.as_str().into());
        out.set_firmware(h.firmware.as_str().into());
        out.set_serial(h.serial.as_str().into());
        out.set_tested(TESTED.contains(&h.product));
        out.set_earbuds(h.is_earbuds());
        out.set_charge(h.charge().map_or(-1, i32::from));
        let cells = [("Left", Part::Left), ("Right", Part::Right), ("Case", Part::Case)].into_iter();
        let cells = cells.filter_map(|(label, part)| {
            let battery = h.battery.iter().find(|b| b.part == part)?;
            Some(ui::Cell { label: label.into(), percent: battery.percent.into() })
        });
        sync(&self.lists.cells, cells.collect());

        let openness = h.openness();
        out.set_now(now(&h).into());
        out.set_now_hint(now_hint(&h, openness).into());
        out.set_outside(openness.unwrap_or(0).into());
        out.set_can_open(outside(&h, 0).is_some());
        self.app.global::<Ink>().set_sheet(sheet(&h, openness));

        let modes = h.listed_modes().map(|m| ui::ModeRow {
            index: m.index.into(),
            name: m.name.as_str().into(),
            summary: summary(m).into(),
            favorite: m.favorite,
            custom: m.custom,
            editable: m.editable.anything(),
        });
        sync(&self.lists.modes, modes.collect());
        let editing = self.app.get_editing();
        if editing >= 0 && h.mode(editing as u8).is_none_or(Mode::is_free_slot) {
            // Deleted from somewhere else.
            self.app.set_editing(-1);
        }
        out.set_has_modes(self.lists.modes.row_count() > 0);
        out.set_current_mode(h.current_mode.map_or(-1, i32::from));
        out.set_can_create(h.free_slot().is_some());
        out.set_modes_full(h.free_slot().is_none() && h.listed_modes().any(|m| m.custom));
        out.set_has_favorites(h.min_favorites > 0);
        out.set_remember_mode(tristate(h.remember_mode));

        let control = h.noise_control();
        out.set_noise_kind(match control {
            None => 0,
            Some(NoiseControl::Live | NoiseControl::Level) => 1,
            Some(NoiseControl::Switch) => 2,
        });
        out.set_noise(10 - i32::from(match (h.live, h.noise_level) {
            (Some(live), _) => if live.wind_block { 0 } else { live.openness },
            (None, Some(level)) => (level.step as u16 * 10 / (level.steps as u16 - 1)) as u8,
            _ => 0,
        }));
        out.set_noise_switch(h.noise_switch.map_or(-1, |value| position(&NOISE_SWITCH, value)));
        out.set_cancelling(h.live.map_or(h.noise_level.is_some_and(|level| level.on), |live| live.cancelling));
        out.set_has_wind_block(h.live.is_some());
        out.set_wind_block(h.live.is_some_and(|live| live.wind_block));
        out.set_immersive(h.immersive_now().map_or(-1, |kind| kind as i32));
        out.set_can_recenter(h.can_recenter);

        let bands = h.eq.iter().map(|b| ui::Band {
            id: b.id.into(),
            name: match b.id {
                0 => "Bass".into(),
                1 => "Mid".into(),
                2 => "Treble".into(),
                other => slint::format!("Band {}", other + 1),
            },
            value: b.value.into(),
            minimum: b.min.into(),
            maximum: b.max.into(),
        });
        sync(&self.lists.bands, bands.collect());
        if h.eq.is_empty() && self.app.get_page() == 1 {
            self.app.set_page(0);
        }
        // The highest level first, or a loud value would be cut off.
        out.set_volume_max(h.volume.map_or(31, |v| v.max.into()));
        out.set_volume(h.volume.map_or(-1, |v| v.level.into()));

        let actions = shortcut_actions(&h);
        sync(&self.lists.shortcuts, actions.iter().map(|&a| action_name(a).unwrap_or("Other").into()).collect());
        out.set_shortcut(h.shortcut.as_ref().map_or(-1, |s| position(&actions, s.action)));
        out.set_shortcut_hint(h.shortcut.as_ref().map_or("", |s| gesture(s.button, s.gesture, h.is_earbuds())).into());
        out.set_self_voice(h.self_voice.map_or(-1, |v| position(&SELF_VOICE, v.level)));
        let auto_offs = auto_offs(&h);
        sync(&self.lists.auto_offs, auto_offs.iter().map(|&m| minutes(m).into()).collect());
        out.set_auto_off(h.auto_off.map_or(-1, |m| position(&auto_offs, m)));
        out.set_auto_pause(tristate(h.auto_pause));
        out.set_auto_answer(tristate(h.auto_answer));
        out.set_prompts(tristate(h.prompts.as_ref().map(|p| p.enabled)));
        out.set_say_battery(tristate(h.prompts.as_ref().and_then(|p| p.say_battery)));
        let languages = h.prompts.as_ref().map(|p| p.languages.clone()).unwrap_or_default();
        sync(&self.lists.languages, languages.iter().map(|&l| language_name(l).into()).collect());
        out.set_language(h.prompts.as_ref().map_or(-1, |p| position(&languages, p.language)));

        out.set_multipoint(tristate(h.multipoint.map(|m| m.on)));
        out.set_can_change_multipoint(h.multipoint.is_some_and(|m| m.can_change));
        let devices = h.paired.iter().enumerate().map(|(index, d)| ui::Device {
            index: index as i32,
            name: d.name.as_str().into(),
            connected: d.connected,
            is_self: d.is_self,
        });
        sync(&self.lists.devices, devices.collect());
        out.set_can_pair(h.can_pair);
        out.set_can_power_off(h.can_power_off);
        let modes_changed = self.headset.borrow().modes != h.modes;
        *self.headset.borrow_mut() = h;
        if modes_changed {
            out.set_revision(out.get_revision().wrapping_add(1));
        }
    }

    fn connect_callbacks(&self, send: Rc<dyn Fn(Command)>) {
        let out = self.app.global::<ui::Headset>();

        // A callback that needs nothing but its own arguments.
        macro_rules! forward {
            ($on:ident, |$($arg:ident),*| $command:expr) => {{
                let send = send.clone();
                out.$on(move |$($arg),*| send($command));
            }};
        }
        // A callback that looks something up in the state first.
        macro_rules! look_up {
            ($on:ident, |$h:ident $(, $arg:ident)*| $command:expr) => {{
                let (send, headset) = (send.clone(), self.headset.clone());
                out.$on(move |$($arg),*| {
                    let command = { let $h = headset.borrow(); $command };
                    if let Some(command) = command {
                        send(command);
                    }
                });
            }};
        }

        let (products, sender) = (self.products.clone(), send.clone());
        out.on_connect(move |index| {
            if let Some(found) = products.borrow().get(index as usize) {
                sender(Command::Connect(found.address));
            }
        });
        forward!(on_release, | | Command::Release);
        out.on_open_page(|page| crate::desktop::open_page(&page));

        forward!(on_select_mode, |index| Command::SelectMode(index as u8));
        forward!(on_favorite, |index, on| Command::SetFavorite(index as u8, on));
        forward!(on_create_mode, | | Command::CreateMode);
        forward!(on_delete_mode, |index| Command::DeleteMode(index as u8));
        look_up!(on_save_mode, |h, edit| h.mode(edit.index as u8).map(|m| Command::SaveMode(edited(m, &edit))));
        let headset = self.headset.clone();
        out.on_edit(move |index| headset.borrow().mode(index as u8).map(to_edit).unwrap_or_default());
        out.on_is_spoken(|name| prompt_for(&name) != 0);
        out.on_clip(|text, bytes| bmap::mode::clip(&text, bytes as usize).into());
        out.on_fit_name(|name| bmap::mode::fit_name(&name).into());
        forward!(on_set_remember_mode, |on| Command::RememberMode(on));

        look_up!(on_set_outside, |h, level| outside(&h, level.clamp(0, 10) as u8));
        forward!(on_set_noise, |level| Command::SetOpenness(10 - level.clamp(0, 10) as u8));
        forward!(on_set_noise_switch, |index| Command::SetNoiseSwitch(NOISE_SWITCH[index as usize]));
        forward!(on_set_cancelling, |on| Command::SetCancelling(on));
        forward!(on_set_wind_block, |on| Command::SetWindBlock(on));
        forward!(on_set_immersive, |kind| Command::SetImmersive(Immersive::from_byte(kind as u8)));
        forward!(on_recenter, | | Command::Recenter);

        forward!(on_set_band, |band, value| Command::SetEq(band as u8, value as i8));
        let sender = send.clone();
        out.on_set_bands(move |bass, mid, treble| {
            for (band, value) in [bass, mid, treble].into_iter().enumerate() {
                sender(Command::SetEq(band as u8, value as i8));
            }
        });
        forward!(on_set_volume, |level| Command::SetVolume(level as u8));

        look_up!(on_set_shortcut, |h, index| {
            shortcut_actions(&h).get(index as usize).map(|&action| Command::SetShortcut(action))
        });
        forward!(on_set_self_voice, |index| Command::SetSelfVoice(SELF_VOICE[index as usize]));
        look_up!(on_set_auto_off, |h, index| {
            auto_offs(&h).get(index as usize).map(|&minutes| Command::SetAutoOff(minutes))
        });
        forward!(on_set_auto_pause, |on| Command::SetAutoPause(on));
        forward!(on_set_auto_answer, |on| Command::SetAutoAnswer(on));
        look_up!(on_set_prompts, |h, on| h.prompts.clone().map(|mut p| {
            p.enabled = on;
            Command::SetPrompts(p)
        }));
        look_up!(on_set_say_battery, |h, on| h.prompts.clone().map(|mut p| {
            p.say_battery = Some(on);
            Command::SetPrompts(p)
        }));
        look_up!(on_set_language, |h, index| h.prompts.clone().and_then(|mut p| {
            p.language = *p.languages.get(index as usize)?;
            Some(Command::SetPrompts(p))
        }));

        forward!(on_set_multipoint, |on| Command::SetMultipoint(on));
        look_up!(on_connect_device, |h, i| h.paired.get(i as usize).map(|d| Command::ConnectDevice(d.address)));
        look_up!(on_disconnect_device, |h, i| h.paired.get(i as usize).map(|d| Command::DisconnectDevice(d.address)));
        look_up!(on_forget_device, |h, i| h.paired.get(i as usize).map(|d| Command::ForgetDevice(d.address)));
        forward!(on_start_pairing, | | Command::StartPairing);
        forward!(on_rename, |name| Command::Rename(name.into()));
        forward!(on_power_off, | | Command::PowerOff);
    }
}

/// Changes only the rows that differ, so the keyboard focus and a slider that
/// is being dragged stay where they are.
fn sync<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    while model.row_count() > rows.len() {
        model.remove(model.row_count() - 1);
    }
    for (at, row) in rows.into_iter().enumerate() {
        match model.row_data(at) {
            Some(shown) if shown == row => {}
            Some(_) => model.set_row_data(at, row),
            None => model.push(row),
        }
    }
}

fn position<T: PartialEq>(list: &[T], value: T) -> i32 {
    list.iter().position(|v| *v == value).map_or(-1, |at| at as i32)
}

fn tristate(value: Option<bool>) -> i32 {
    value.map_or(-1, i32::from)
}

/// Built-in names are left out, since a second "Quiet" would only confuse.
fn pickable_names() -> impl Iterator<Item = &'static str> {
    let built_in = ["", "Quiet", "Aware", "Immersion", "Stereo", "Cinema"];
    SPOKEN_NAMES.into_iter().filter(move |name| !built_in.contains(name))
}

fn now(h: &Headset) -> String {
    if let Some(mode) = h.current() {
        return mode.name.clone();
    }
    match h.openness() {
        None if h.adjusted => "Custom",
        Some(0) => "Quiet",
        Some(7) => "Noise cancelling off",
        Some(10) => "Aware",
        Some(_) => "Noise cancelling",
        None => "Connected",
    }
    .to_owned()
}

fn now_hint(h: &Headset, openness: Option<u8>) -> String {
    let off = h.noise_control().is_some() && openness == Some(7);
    let immersive = h.immersive_now();
    let own = h.current().filter(|m| m.understood).map(|m| m.immersive);
    let changed = h.adjusted || (immersive.is_some() && own.is_some() && immersive != own);
    let place = match immersive {
        Some(Immersive::Off) if changed => " Not immersive until you switch modes.",
        _ if changed => " Immersive until you switch modes.",
        Some(Immersive::Still) => " The sound stays in front of you.",
        Some(Immersive::Motion) => " The sound turns with your head.",
        _ => "",
    };
    let hint = match openness {
        _ if off && h.current().is_some() => "Noise cancelling is off.",
        _ if off => "",
        Some(0) => "The outside is blocked out.",
        Some(1..=4) => "Most of the outside is blocked out.",
        Some(5..=9) => "Some of the outside comes through.",
        Some(_) => "You can hear what's around you.",
        None if h.adjusted => return "Immersive audio was changed, so this isn't one of your modes.".to_owned(),
        None => "",
    };
    format!("{hint}{place}").trim().to_owned()
}

/// What to send when the waves in the figure are dragged: the level itself
/// where the headphones take one, otherwise a change to the mode in use.
fn outside(h: &Headset, openness: u8) -> Option<Command> {
    match h.noise_control() {
        Some(NoiseControl::Live) => {
            h.live.is_some_and(|live| live.cancelling && !live.wind_block).then_some(Command::SetOpenness(openness))
        }
        Some(NoiseControl::Level) => {
            h.noise_level.is_some_and(|level| level.on).then_some(Command::SetOpenness(openness))
        }
        Some(NoiseControl::Switch) => None,
        None => {
            let mode = h.current().filter(|m| m.editable.noise() && !m.wind_block)?;
            Some(Command::SaveMode(Mode { openness, ..mode.clone() }))
        }
    }
}

/// Every mode keeps its own color. Without modes the noise level picks one.
fn sheet(h: &Headset, openness: Option<u8>) -> i32 {
    match (h.current_mode, openness) {
        (Some(mode), _) => i32::from(mode) % BLANK_SHEET,
        (None, Some(0)) => 0,
        (None, Some(1..=6)) => 3,
        (None, Some(10)) => 1,
        _ => 5,
    }
}

fn summary(mode: &Mode) -> String {
    if !mode.understood {
        return String::new();
    }
    let mut parts = vec![match mode.openness {
        0 => "Full noise cancelling".to_owned(),
        10 => "Lets the outside in".to_owned(),
        n => format!("Noise cancelling {} of 10", 10 - n),
    }];
    match mode.immersive {
        Immersive::Off => {}
        Immersive::Still => parts.push("immersive audio, still".to_owned()),
        Immersive::Motion => parts.push("immersive audio, in motion".to_owned()),
    }
    if mode.wind_block {
        parts.push("Wind Block".to_owned());
    }
    if mode.active_sense {
        parts.push("ActiveSense".to_owned());
    }
    parts.join(" + ")
}

fn to_edit(mode: &Mode) -> ui::ModeEdit {
    ui::ModeEdit {
        index: mode.index.into(),
        name: mode.name.as_str().into(),
        spoken: mode.prompt[1] != 0,
        custom: mode.custom,
        noise: 10 - i32::from(mode.openness),
        immersive: mode.immersive as i32,
        wind_block: mode.wind_block,
        active_sense: mode.active_sense,
        can_noise: mode.editable.noise(),
        can_immersive: mode.editable.immersive(),
        can_wind_block: mode.editable.wind_block(),
        can_active_sense: mode.editable.active_sense(),
    }
}

fn edited(stored: &Mode, edit: &ui::ModeEdit) -> Mode {
    let mut mode = stored.clone();
    if mode.custom && edit.name != mode.name.as_str() && !edit.name.trim().is_empty() {
        mode.rename(&edit.name);
    }
    mode.openness = 10 - edit.noise.clamp(0, 10) as u8;
    mode.immersive = Immersive::from_byte(edit.immersive as u8);
    mode.wind_block = edit.wind_block;
    mode.active_sense = edit.active_sense;
    mode
}

fn shortcut_actions(h: &Headset) -> Vec<u8> {
    let Some(shortcut) = &h.shortcut else { return Vec::new() };
    let mut actions = shortcut.offered.clone();
    actions.retain(|&a| action_name(a).is_some() || a == shortcut.action);
    if !actions.contains(&shortcut.action) {
        actions.push(shortcut.action);
    }
    // "Nothing" reads best at the end.
    actions.sort_by_key(|&a| a == 14);
    actions
}

fn gesture(button: u8, gesture: u8, earbuds: bool) -> &'static str {
    match (button, gesture) {
        _ if earbuds => "What happens when you touch and hold an earbud.",
        (0x80, 9) => "What happens when you touch and hold the volume strip.",
        (0x10, _) => "What the Action button does.",
        (_, 5 | 9) => "What happens when you press and hold the button.",
        _ => "What the button does.",
    }
}

fn auto_offs(h: &Headset) -> Vec<u16> {
    let mut choices = AUTO_OFFS.to_vec();
    if let Some(current) = h.auto_off.filter(|m| !AUTO_OFFS.contains(m)) {
        choices.insert(0, current);
    }
    choices
}

fn minutes(minutes: u16) -> String {
    match minutes {
        0 => "Never".to_owned(),
        60 => "1 hour".to_owned(),
        m if m % 60 == 0 => format!("{} hours", m / 60),
        m => format!("{m} minutes"),
    }
}
