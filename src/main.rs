#![cfg_attr(not(test), windows_subsystem = "windows")]
#![forbid(unsafe_code)]
mod proxy;
mod routes;
mod socks;
mod stats;
mod transport;

mod app;
mod art;
mod desktop;
mod icon;
mod settings;
mod tray;

#[cfg(not(test))]
const TITLE: &str = "TG Gate";
#[cfg(test)]
const TITLE: &str = "TG Gate - tray integration test";

fn main() -> eframe::Result<()> {
    use eframe::egui::{IconData, ViewportBuilder};
    use winsafe::{GetLastError, HEVENT, co};
    // An auto-reset event both owns the session-local name and lets a
    // second launch restore the original window from the tray.
    let reopen = HEVENT::CreateEvent(None, false, false, Some(r"Local\TGGate.Show.9807D4A8"));
    if let Ok(ref event) = reopen
        && GetLastError() == co::ERROR::ALREADY_EXISTS
    {
        let _ = event.SetEvent();
        return Ok(());
    }
    let auto_start = std::env::args_os().skip(1).any(|s| s == "--start");
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size(app::SIZE)
            .with_decorations(false)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(IconData {
                rgba: icon::rgba(64),
                width: 64,
                height: 64,
            }),
        centered: true,
        ..Default::default()
    };
    desktop::run(options, move |gate| {
        if auto_start {
            gate.toggle();
        }
        if let Ok(event) = reopen {
            let notify = gate.notify();
            std::thread::spawn(move || {
                while let Ok(co::WAIT::OBJECT_0) = event.WaitForSingleObject(None) {
                    if let Some(tx) = &notify {
                        tx.send(tray::Action::Show);
                    }
                }
            });
        }
    })
}
