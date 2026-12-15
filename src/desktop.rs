use crate::{TITLE, app::Gate};
use eframe::{EframeWinitApplication, UserEvent};
use std::{cell::Cell, rc::Rc};
use winit::{
    application::ApplicationHandler,
    event::{StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::WindowId,
};

struct Desktop<'a> {
    app: EframeWinitApplication<'a>,
    hidden: Rc<Cell<bool>>,
}

pub fn run(
    mut options: eframe::NativeOptions,
    created: impl FnOnce(&mut Gate),
) -> eframe::Result<()> {
    let mut builder = EventLoop::<UserEvent>::with_user_event();
    if let Some(hook) = options.event_loop_builder.take() {
        hook(&mut builder);
    }
    let event_loop = builder.build()?;
    let hidden = Rc::new(Cell::new(false));
    let state = hidden.clone();
    let app = eframe::create_native(
        TITLE,
        options,
        Box::new(move |cc| {
            let mut gate = Gate::new(&cc.egui_ctx, state);
            created(&mut gate);
            Ok(Box::new(gate))
        }),
        &event_loop,
    );
    event_loop.run_app(&mut Desktop { app, hidden })?;
    Ok(())
}

impl ApplicationHandler<UserEvent> for Desktop<'_> {
    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        // Forward timer wakeups so traffic counters refresh without input.
        self.app.new_events(el, cause);
    }
    fn resumed(&mut self, el: &ActiveEventLoop) {
        self.app.resumed(el);
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.app.window_event(el, id, event);
    }
    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        self.app.user_event(el, event);
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.app.about_to_wait(el);
        // eframe polls until the next WM_PAINT, which a hidden Windows
        // viewport never receives. Tray callbacks wake the native loop.
        if self.hidden.get() {
            el.set_control_flow(ControlFlow::Wait);
        }
    }
    fn exiting(&mut self, el: &ActiveEventLoop) {
        self.app.exiting(el);
    }
}
