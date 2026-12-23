//! `--snapshot <file> [--page <n>] [--edit <mode>] [--look dark|light]
//! [--size <w>x<h>] [--wait <ms>] [--mode <n>] [--immersive <n>]
//! [--do "click 60,36; type Ferry; press enter; drag 280,400,200,400"]`
//! saves a picture of the window once it has settled, then quits. The setup
//! window takes `--step <n>`, `--progress <0 to 1>`, `--size` and `--look`.

use std::fs::File;
use std::time::Duration;

use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Timer, Window};

use crate::view::ui::{Setup, Step};
use crate::view::{App, Ink, ui};

pub fn arrange(app: &App) {
    let args: Vec<String> = std::env::args().collect();
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|at| args.get(at + 1)).cloned();
    let Some(path) = value("--snapshot") else { return };
    let number = |flag: &str| value(flag).and_then(|v| v.parse::<i32>().ok());
    if let Some(size) = value("--size") {
        resize(app.as_weak(), &size);
    }
    if let Some(look) = value("--look") {
        app.global::<Ink>().invoke_use(look == "dark");
    }
    let (page, edit) = (number("--page"), number("--edit"));
    let (mode, immersive) = (number("--mode"), number("--immersive"));
    let script = value("--do").unwrap_or_default();
    let wait = number("--wait").unwrap_or(1600) as u64;

    let weak = app.as_weak();
    Timer::single_shot(Duration::from_millis(wait), move || {
        let app = weak.unwrap();
        let headset = app.global::<ui::Headset>();
        if let Some(mode) = mode {
            headset.invoke_select_mode(mode);
        }
        if let Some(immersive) = immersive {
            headset.invoke_set_immersive(immersive);
        }
        if let Some(page) = page {
            app.set_page(page);
        }
        if let Some(edit) = edit {
            app.set_editing(edit);
        }
        let mut after = 900;
        for action in script.split(';').map(|action| action.trim().to_owned()).filter(|action| !action.is_empty()) {
            let app = app.as_weak();
            Timer::single_shot(Duration::from_millis(after), move || act(app.unwrap().window(), &action));
            after += 300;
        }
        let weak = app.as_weak();
        Timer::single_shot(Duration::from_millis(after + 1700), move || {
            save(weak.unwrap().window(), &path);
        });
    });
}

pub fn arrange_setup(setup: &Setup) {
    let args: Vec<String> = std::env::args().collect();
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|at| args.get(at + 1)).cloned();
    let Some(path) = value("--snapshot") else { return };
    if let Some(look) = value("--look") {
        setup.global::<Ink>().invoke_use(look == "dark");
    }
    if let Some(size) = value("--size") {
        resize(setup.as_weak(), &size);
    }
    let steps = [Step::Hello, Step::Where, Step::Working, Step::Done, Step::Stuck];
    setup.set_step(steps[value("--step").map_or(0, |n| n.parse().unwrap())]);
    setup.set_progress(value("--progress").map_or(0.0, |n| n.parse().unwrap()));
    setup.set_doing("Placing the shortcuts".into());
    setup.set_trouble("Windows doesn't allow changes in that folder. Go back and pick another one.".into());
    let weak = setup.as_weak();
    Timer::single_shot(Duration::from_millis(2000), move || save(weak.unwrap().window(), &path));
}

fn save(window: &Window, path: &str) {
    let picture = window.take_snapshot().expect("no picture");
    let file = File::create(path).expect("cannot write the picture");
    let mut encoder = png::Encoder::new(file, picture.width(), picture.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header().unwrap().write_image_data(picture.as_bytes()).unwrap();
    slint::quit_event_loop().unwrap();
}

/// Once the window is there, which is after it got its usual size.
fn resize<T: ComponentHandle + 'static>(window: slint::Weak<T>, size: &str) {
    let (w, h) = size.split_once('x').expect("a size is written 1040x720");
    let size = LogicalSize::new(w.parse().unwrap(), h.parse().unwrap());
    Timer::single_shot(Duration::from_millis(200), move || window.unwrap().window().set_size(size));
}

fn act(window: &Window, action: &str) {
    let (what, with) = action.split_once(' ').expect("an action needs a value");
    let points = || with.split(',').map(|n| n.trim().parse().unwrap()).collect::<Vec<f32>>();
    let strike = |text: slint::SharedString| {
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
    };
    match what {
        "click" => press_and_drag(window, (points()[0], points()[1]), (points()[0], points()[1])),
        "drag" => press_and_drag(window, (points()[0], points()[1]), (points()[2], points()[3])),
        "type" => with.chars().for_each(|letter| strike(letter.into())),
        "press" => strike(match with {
            "enter" => Key::Return.into(),
            "escape" => Key::Escape.into(),
            "tab" => Key::Tab.into(),
            "up" => Key::UpArrow.into(),
            "down" => Key::DownArrow.into(),
            "end" => Key::End.into(),
            "backspace" => Key::Backspace.into(),
            other => other.into(),
        }),
        _ => panic!("no such action: {what}"),
    }
}

fn press_and_drag(window: &Window, from: (f32, f32), to: (f32, f32)) {
    let at = |part: f32| LogicalPosition::new(from.0 + (to.0 - from.0) * part, from.1 + (to.1 - from.1) * part);
    let button = PointerEventButton::Left;
    window.dispatch_event(WindowEvent::PointerMoved { position: at(0.0) });
    window.dispatch_event(WindowEvent::PointerPressed { position: at(0.0), button });
    for step in 1..=10 {
        window.dispatch_event(WindowEvent::PointerMoved { position: at(step as f32 / 10.0) });
    }
    window.dispatch_event(WindowEvent::PointerReleased { position: at(1.0), button });
}
