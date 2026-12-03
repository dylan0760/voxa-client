//! Keeps Voxa going while it has no window. Android takes an app's window away whenever
//! the app leaves the screen, and eframe only runs an app that has one: nothing would
//! handle what the server sends, so the people, the chat and a lost connection would all
//! go unnoticed until Voxa is opened again. This sits between winit and eframe and, while
//! there is no window, runs Voxa's own round (`VoxaApp::tick`) a few times a second - if
//! there is something to keep going (`VoxaApp::works_in_background`).
//!
//! It also ends Voxa when Android has taken its screen down for good (swiped away from
//! the recent apps): nothing of the run can be shown again, and Android waits for it.
use crate::app::VoxaApp;
use std::{
    cell::{OnceCell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};
use winit::{
    application::ApplicationHandler,
    event::{DeviceEvent, DeviceId, StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow},
    window::WindowId,
};

/// How often Voxa looks after its connection while it is not on screen.
const ROUND: Duration = Duration::from_millis(250);

/// The app: eframe makes it once Android gives it a window, and draws it; the pump runs
/// it while it is not seen.
pub type Shared = Rc<OnceCell<Rc<RefCell<VoxaApp>>>>;

/// What eframe gets as its app: it hands everything on to the shared one.
pub struct Shell(pub Rc<RefCell<VoxaApp>>);

impl eframe::App for Shell {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.0.borrow_mut().logic(ctx, frame);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.0.borrow_mut().raw_input_hook(ctx, raw_input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.0.borrow_mut().ui(ui, frame);
    }

    fn on_exit(&mut self) {
        self.0.borrow_mut().on_exit();
    }
}

pub struct Pump<'a> {
    /// eframe's side of the event loop: the window and the frames drawn in it.
    drawn: eframe::EframeWinitApplication<'a>,
    app: Shared,
    /// Android has given Voxa a window: it is on screen.
    window: bool,
    /// The last round run here.
    round: Option<Instant>,
}

impl<'a> Pump<'a> {
    pub fn new(drawn: eframe::EframeWinitApplication<'a>, app: Shared) -> Self {
        Pump { drawn, app, window: false, round: None }
    }
}

impl ApplicationHandler<eframe::UserEvent> for Pump<'_> {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        self.drawn.new_events(event_loop, cause);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.window = true;
        // The first time, this is where eframe makes the app.
        self.drawn.resumed(event_loop);
        if let Some(app) = self.app.get() {
            app.borrow_mut().set_background(false);
        }
        log::info!("Voxa is on screen");
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        self.window = false;
        self.drawn.suspended(event_loop);
        if let Some(app) = self.app.get() {
            let mut app = app.borrow_mut();
            app.set_background(true);
            log::info!("Voxa left the screen{}", if app.works_in_background() { " and keeps going" } else { "" });
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: eframe::UserEvent) {
        self.drawn.user_event(event_loop, event);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, event: WindowEvent) {
        self.drawn.window_event(event_loop, window_id, event);
    }

    fn device_event(&mut self, event_loop: &ActiveEventLoop, device_id: DeviceId, event: DeviceEvent) {
        self.drawn.device_event(event_loop, device_id, event);
    }

    /// The end of every turn of the event loop. Without a window those only come when
    /// Android has news (winit lets nothing else wake a paused app) and when the time asked
    /// for below is up.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.drawn.about_to_wait(event_loop);
        if self.window {
            return;
        }
        if crate::mobile::activity_gone() {
            log::info!("Voxa's screen is gone for good: closing");
            event_loop.exit();
            return;
        }
        let Some(app) = self.app.get() else { return };
        let mut app = app.borrow_mut();
        if !app.works_in_background() {
            return;
        }
        let now = Instant::now();
        if self.round.is_none_or(|at| now.duration_since(at) >= ROUND) {
            self.round = Some(now);
            app.background_tick();
            // (That round may have ended the connection.)
            if !app.works_in_background() {
                return;
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.round.unwrap_or(now) + ROUND));
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        self.drawn.exiting(event_loop);
    }

    fn memory_warning(&mut self, event_loop: &ActiveEventLoop) {
        self.drawn.memory_warning(event_loop);
    }
}
