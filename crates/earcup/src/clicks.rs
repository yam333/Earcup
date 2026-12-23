//! Clicks through the real windows, on a screen and a clock that only exist
//! in the test.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Key, Platform, PointerEventButton, WindowAdapter, WindowEvent, set_platform};
use slint::platform::update_timers_and_animations;
use slint::{ComponentHandle, LogicalPosition, LogicalSize, PlatformError, SharedString, Window};

use crate::session::{Phase, Update};
use crate::view::View;
use crate::view::ui::{App, Setup, Step};

struct Screen {
    clock: Rc<Cell<u64>>,
}

impl Platform for Screen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
    fn duration_since_start(&self) -> Duration {
        Duration::from_millis(self.clock.get())
    }
}

/// Every test has a thread of its own, and with it a screen.
fn screen() -> Rc<Cell<u64>> {
    let clock = Rc::new(Cell::new(0));
    set_platform(Box::new(Screen { clock: clock.clone() })).unwrap();
    clock
}

struct Hand<'a> {
    window: &'a Window,
    clock: Rc<Cell<u64>>,
}

impl Hand<'_> {
    fn wait(&self, milliseconds: u64) {
        for _ in 0..milliseconds / 10 {
            self.clock.set(self.clock.get() + 10);
            update_timers_and_animations();
        }
    }
    fn click(&self, x: f32, y: f32) {
        let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
        self.window.dispatch_event(WindowEvent::PointerMoved { position });
        self.window.dispatch_event(WindowEvent::PointerPressed { position, button });
        self.wait(50);
        self.window.dispatch_event(WindowEvent::PointerReleased { position, button });
        self.wait(50);
    }
    fn press(&self, key: impl Into<SharedString>) {
        let text = key.into();
        self.window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        self.window.dispatch_event(WindowEvent::KeyReleased { text });
        self.wait(20);
    }
}

const NEXT: (f32, f32) = (80.0, 505.0);
const BACK: (f32, f32) = (160.0, 505.0);

fn setup() -> (Setup, Rc<Cell<u64>>, Rc<Cell<u32>>) {
    let clock = screen();
    let window = Setup::new().unwrap();
    window.window().set_size(LogicalSize::new(960.0, 640.0));
    window.show().unwrap();
    window.window().dispatch_event(WindowEvent::WindowActiveChanged(true));
    let begun = Rc::new(Cell::new(0));
    window.on_begin({
        let (begun, weak) = (begun.clone(), window.as_weak());
        move || {
            begun.set(begun.get() + 1);
            weak.unwrap().set_step(Step::Working);
        }
    });
    (window, clock, begun)
}

#[test]
fn setup_goes_step_by_step() {
    let (setup, clock, begun) = setup();
    let hand = Hand { window: setup.window(), clock };
    hand.wait(100);

    // A double-click on Next must not press Install.
    hand.click(NEXT.0, NEXT.1);
    assert!(setup.get_step() == Step::Where);
    hand.click(NEXT.0, NEXT.1);
    assert!(setup.get_step() == Step::Where && begun.get() == 0);

    hand.wait(700);
    hand.click(BACK.0, BACK.1);
    assert!(setup.get_step() == Step::Hello);
    hand.wait(700);
    hand.click(NEXT.0, NEXT.1);
    hand.wait(700);
    hand.click(NEXT.0, NEXT.1);
    assert!(setup.get_step() == Step::Working && begun.get() == 1);

    // Trying again works too.
    hand.wait(700);
    setup.set_step(Step::Stuck);
    hand.wait(700);
    hand.click(NEXT.0, NEXT.1);
    assert_eq!(begun.get(), 2);
}

#[test]
fn setup_needs_no_mouse() {
    for first in ["", "\t"] {
        let begun = std::thread::spawn(move || {
            let (setup, clock, begun) = setup();
            let hand = Hand { window: setup.window(), clock };
            hand.wait(100);
            // With and without going to the button first.
            if !first.is_empty() {
                hand.press(Key::Tab);
            }
            hand.press(Key::Return);
            assert!(setup.get_step() == Step::Where);
            hand.wait(700);
            hand.press(Key::Return);
            assert!(setup.get_step() == Step::Working);
            begun.get()
        });
        assert_eq!(begun.join().unwrap(), 1);
    }
}

#[test]
fn a_notice_goes_away_and_a_new_one_gets_its_full_time() {
    let clock = screen();
    let app = App::new().unwrap();
    app.show().unwrap();
    let hand = Hand { window: app.window(), clock };
    hand.wait(100);
    for _ in 0..2 {
        app.invoke_show_notice("First".into());
        hand.wait(6000);
        app.invoke_show_notice("Second".into());
        hand.wait(6000);
        assert_eq!(app.get_notice(), "Second");
        hand.wait(3000);
        assert_eq!(app.get_notice(), "");
    }
}

#[test]
fn a_new_list_leaves_the_notice_alone() {
    let _clock = screen();
    let app = App::new().unwrap();
    let view = View::new(app.clone_strong(), |_| {});
    view.update(Update::Phase(Phase::Idle(Vec::new())));
    view.update(Update::Notice("They didn't answer.".into()));
    view.update(Update::Phase(Phase::Idle(Vec::new())));
    assert_eq!(app.get_notice(), "They didn't answer.");
    view.update(Update::Phase(Phase::Connecting("Living room".into())));
    assert_eq!(app.get_notice(), "");
}
