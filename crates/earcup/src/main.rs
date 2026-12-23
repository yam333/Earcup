#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bluetooth;
#[cfg(test)]
mod clicks;
mod demo;
mod desktop;
mod headset;
mod install;
mod session;
mod setup;
#[cfg(feature = "snapshot")]
mod snapshot;
mod view;

use std::cell::RefCell;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use slint::{CloseRequestResponse, ComponentHandle, Timer};

use session::{Command, Event, Radio, Session};
use view::{App, Ink, View};

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
}

fn main() -> Result<(), slint::PlatformError> {
    if let Some(job) = setup::job() {
        return setup::run(job);
    }
    // `--demo` alone stands in for the QC Ultra Headphones; `--demo=qc35`,
    // `nc700`, `ultra2`, `earbuds`, `away`, `blocked` and `nothing` also work.
    let demo = std::env::args().find_map(|arg| {
        arg.strip_prefix("--demo").map(|rest| rest.trim_start_matches('=').to_owned())
    });
    if demo.is_none() && !desktop::only_copy() {
        return Ok(());
    }
    let radio: Box<dyn Radio> = match demo {
        Some(kind) => Box::new(demo::DemoRadio::new(&kind)),
        None => Box::new(bluetooth::WindowsRadio),
    };

    let app = App::new()?;
    app.set_version(env!("CARGO_PKG_VERSION").into());
    app.global::<Ink>().set_animate(desktop::animations_enabled());

    let (sender, events) = mpsc::channel();
    let send = {
        let commands = sender.clone();
        move |command| {
            let _ = commands.send(Event::Ui(command));
        }
    };
    VIEW.set(Some(View::new(app.clone_strong(), send.clone())));

    let session = Session::new(radio, (sender, events), |update| {
        let _ = slint::invoke_from_event_loop(move || {
            VIEW.with_borrow(|view| {
                if let Some(view) = view {
                    view.update(update);
                }
            })
        });
    });
    let worker = thread::spawn(move || session.run());

    app.window().on_close_requested({
        let weak = app.as_weak();
        move || {
            // A name that is still being typed gets saved first.
            weak.unwrap().invoke_finish_typing();
            let weak = weak.clone();
            Timer::single_shot(Duration::from_millis(30), move || weak.unwrap().hide().unwrap());
            CloseRequestResponse::KeepWindowShown
        }
    });

    #[cfg(feature = "snapshot")]
    snapshot::arrange(&app);
    desktop::fit(app.window(), 1040, 720);
    let closed = app.run();

    // A change made right before closing still has to reach the headphones.
    send(Command::Quit);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !worker.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    closed
}
