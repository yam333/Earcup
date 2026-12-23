//! The setup window. Earcup is its own installer: it installs itself when the
//! file is called "Earcup Setup", and removes itself with `--uninstall`.
//! `--quiet` does either without a window.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::thread;
use std::time::Duration;
use std::{env, process};

use slint::{CloseRequestResponse, ComponentHandle, PlatformError, Timer};

use crate::desktop;
use crate::install::{self, Plan};
use crate::view::ui::{Ink, Setup, Step};

thread_local! {
    /// While the folder dialog is open.
    static PICKING: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Copy, PartialEq)]
pub enum Job {
    Install,
    Remove,
}

pub fn job() -> Option<Job> {
    let has = |flag: &str| env::args().any(|arg| arg == flag);
    let called_setup = || {
        let file = env::current_exe().ok()?;
        Some(file.file_stem()?.to_string_lossy().to_lowercase().contains("setup"))
    };
    if has("--uninstall") {
        Some(Job::Remove)
    } else if has("--setup") || called_setup() == Some(true) {
        Some(Job::Install)
    } else {
        None
    }
}

pub fn run(job: Job) -> Result<(), PlatformError> {
    let com = install::Com::start();
    let there = install::installed();
    drop(com);
    let version = there.as_ref().map(|there| there.version.clone()).unwrap_or_default();
    let plan = there.map_or_else(Plan::new, |there| there.plan);
    if env::args().any(|arg| arg == "--quiet") {
        let done = carry_out(job, &plan, |_| {}).is_ok();
        install::clean_up();
        process::exit(if done { 0 } else { 1 });
    }

    if !desktop::only_setup() {
        return Ok(());
    }

    let window = Setup::new()?;
    window.set_older(is_older(env!("CARGO_PKG_VERSION"), &version));
    window.set_removing(job == Job::Remove);
    window.set_version(env!("CARGO_PKG_VERSION").into());
    window.set_version_here(version.into());
    window.set_megabytes(install::size().div_ceil(1 << 20) as i32);
    window.set_open_now(desktop::app_is_open());
    window.set_folder(show(&plan.folder));
    window.set_start_menu(plan.start_menu);
    window.set_desktop(plan.desktop);
    let animate = desktop::animations_enabled();
    window.global::<Ink>().set_animate(animate);
    let plan = Rc::new(RefCell::new(plan));

    window.on_change_folder({
        let (weak, plan) = (window.as_weak(), plan.clone());
        move || {
            // One dialog is enough, however often the button is clicked.
            if PICKING.replace(true) {
                return;
            }
            let from = plan.borrow().folder.clone();
            let owner = desktop::window_in_front();
            let weak = weak.clone();
            thread::spawn(move || {
                let picked = install::pick_folder(owner, &from).map(install::own_folder);
                let _ = weak.upgrade_in_event_loop(move |window| {
                    PICKING.set(false);
                    if let Some(folder) = picked {
                        window.invoke_picked(folder.display().to_string().into());
                    }
                });
            });
        }
    });
    window.on_picked({
        let (weak, plan) = (window.as_weak(), plan.clone());
        move |folder| {
            plan.borrow_mut().folder = folder.as_str().into();
            weak.unwrap().set_folder(show(Path::new(folder.as_str())));
        }
    });
    window.on_begin({
        let (weak, plan) = (window.as_weak(), plan.clone());
        move || {
            let window = weak.unwrap();
            let mut plan = plan.borrow_mut();
            (plan.start_menu, plan.desktop) = (window.get_start_menu(), window.get_desktop());
            window.set_progress(0.0);
            window.set_step(Step::Working);
            let (plan, weak) = (plan.clone(), weak.clone());
            thread::spawn(move || {
                // It is over in a blink. Held back enough to see what happens.
                let pause = Duration::from_millis(if animate { 450 } else { 0 });
                thread::sleep(pause);
                let mut done = 0;
                let result = carry_out(job, &plan, |doing| {
                    let doing = doing.to_owned();
                    done += 1;
                    let _ = weak.upgrade_in_event_loop(move |window| {
                        window.set_doing(doing.into());
                        window.set_progress((done as f32 / 3.0).min(1.0));
                    });
                    thread::sleep(pause);
                });
                thread::sleep(pause);
                let _ = weak.upgrade_in_event_loop(move |window| match result {
                    Ok(()) => window.set_step(Step::Done),
                    Err(trouble) => {
                        window.set_trouble(trouble.into());
                        window.set_step(Step::Stuck);
                    }
                });
            });
        }
    });
    window.on_open_app({
        let (weak, plan) = (window.as_weak(), plan.clone());
        move || match install::start(&plan.borrow().folder) {
            Ok(()) => weak.unwrap().hide().unwrap(),
            Err(error) => {
                let window = weak.unwrap();
                window.set_trouble(format!("Earcup is installed but would not open. Windows says: {error}").into());
                window.set_step(Step::Stuck);
            }
        }
    });
    window.on_leave({
        let weak = window.as_weak();
        move || weak.unwrap().hide().unwrap()
    });
    window.window().on_close_requested({
        let weak = window.as_weak();
        move || {
            let busy = weak.unwrap().get_step() == Step::Working;
            if busy { CloseRequestResponse::KeepWindowShown } else { CloseRequestResponse::HideWindow }
        }
    });
    window.on_tinted(|paper, ink| desktop::color_title_bar("Earcup Setup", [paper, ink]));
    // The window is only there once the event loop runs.
    Timer::single_shot(Duration::ZERO, {
        let weak = window.as_weak();
        move || weak.unwrap().invoke_tint()
    });

    #[cfg(feature = "snapshot")]
    crate::snapshot::arrange_setup(&window);
    desktop::fit(window.window(), 960, 640);
    let closed = window.run();
    install::clean_up();
    closed
}

fn carry_out(job: Job, plan: &Plan, step: impl FnMut(&str)) -> Result<(), String> {
    match job {
        Job::Install => install::install(plan, step),
        Job::Remove => install::remove(step),
    }
}

fn is_older(version: &str, than: &str) -> bool {
    let parts = |text: &str| -> Vec<u32> { text.split('.').map_while(|part| part.parse().ok()).collect() };
    parts(version) < parts(than)
}

/// Paths are long and the column is not: the start of a long one is left out.
/// The folder that was picked, around Earcup's own, is always there.
fn show(folder: &Path) -> slint::SharedString {
    let full = folder.display().to_string();
    let length = |text: &str| text.chars().count();
    if length(&full) <= 34 {
        return full.into();
    }
    let parts: Vec<&str> = full.split('\\').collect();
    let mut tail = parts.len() - 1;
    while tail > 2 && length(&parts[tail - 1..].join("\\")) <= 28 {
        tail -= 1;
    }
    let mut end = parts[tail..].join("\\");
    if tail > 1 && tail == parts.len() - 1 {
        let picked: String = parts[tail - 1].chars().take(18).collect();
        end = format!("{}\u{2026}\\{end}", picked.trim_end());
        tail -= 1;
    }
    let left_out = if tail > 1 { "\u{2026}\\" } else { "" };
    format!("{}\\{left_out}{end}", parts[0]).into()
}

#[cfg(test)]
mod tests {
    use super::{is_older, show};
    use std::path::Path;

    #[test]
    fn knows_an_older_version() {
        assert!(is_older("0.9.0", "0.10.0"));
        assert!(is_older("0.1.0", "1.0.0"));
        assert!(!is_older("0.1.0", "0.1.0"));
        assert!(!is_older("0.1.0", ""));
    }

    #[test]
    fn long_folders_keep_their_drive_and_their_end() {
        assert_eq!(show(Path::new(r"D:\Tools\Earcup")), r"D:\Tools\Earcup");
        assert_eq!(
            show(Path::new(r"C:\Users\someone\AppData\Local\Programs\Earcup")),
            "C:\\\u{2026}\\Local\\Programs\\Earcup"
        );
        assert_eq!(
            show(Path::new(r"D:\Things\Programs that I hardly ever use\Earcup")),
            "D:\\\u{2026}\\Programs that I ha\u{2026}\\Earcup"
        );
        assert_eq!(
            show(Path::new(r"D:\Programs that I hardly ever use\Earcup")),
            "D:\\Programs that I ha\u{2026}\\Earcup"
        );
        assert_eq!(show(Path::new("C:\\Users\\someone\\תוכנות\\Earcup")).chars().count(), 30);
    }
}
