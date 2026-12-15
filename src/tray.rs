use crate::icon;
use eframe::egui::Context;
use std::sync::mpsc::{self, Receiver};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

pub enum Action {
    Show,
    #[cfg(test)]
    Hide,
    Toggle,
    Exit,
}

#[derive(Clone)]
pub struct Notify {
    thread_id: u32,
    sender: mpsc::Sender<Action>,
    ctx: Context,
}

impl Notify {
    #[cfg(test)]
    pub fn context(&self) -> Context {
        self.ctx.clone()
    }

    pub fn send(&self, action: Action) {
        let _ = self.sender.send(action);
        // A hidden HWND does not get WM_PAINT. Restore only our own viewport
        // before asking eframe to consume the action, even after long idle.
        let _ = winsafe::EnumThreadWindows(self.thread_id, |window| {
            if !window.IsWindowVisible() && window.GetWindowText().as_deref() == Ok(crate::TITLE) {
                let _ = window.ShowWindowAsync(winsafe::co::SW::SHOW);
            }
            true
        });
        self.ctx.request_repaint();
    }
}

pub struct Tray {
    pub notify: Notify,
    icon: TrayIcon,
    toggle: MenuItem,
    pub events: Receiver<Action>,
}

impl Tray {
    pub fn create(ctx: &Context) -> Result<Self, Box<dyn std::error::Error>> {
        let show = MenuItem::with_id("show", "Открыть TG Gate", true, None);
        let toggle = MenuItem::with_id("toggle", "Включить защиту", true, None);
        let exit = MenuItem::with_id("exit", "Выйти", true, None);
        let menu = Menu::with_items(&[&show, &toggle, &PredefinedMenuItem::separator(), &exit])?;
        let icon = TrayIconBuilder::new()
            .with_tooltip("TG Gate · прокси выключен")
            .with_icon(Icon::from_rgba(icon::rgba(32), 32, 32)?)
            .with_menu_on_left_click(false)
            .with_menu(Box::new(menu))
            .build()?;
        let (sender, events) = mpsc::channel();
        let notify = Notify {
            thread_id: winsafe::GetCurrentThreadId(),
            sender,
            ctx: ctx.clone(),
        };
        let menu_tx = notify.clone();
        let tx = notify.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                tx.send(Action::Show);
            }
        }));
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let action = match event.id.0.as_str() {
                "show" => Action::Show,
                "toggle" => Action::Toggle,
                "exit" => Action::Exit,
                _ => return,
            };
            menu_tx.send(action);
        }));
        Ok(Self {
            notify,
            icon,
            toggle,
            events,
        })
    }
    pub fn update(&self, port: Option<u16>) {
        self.toggle.set_text(if port.is_some() {
            "Отключить"
        } else {
            "Включить защиту"
        });
        let tooltip = port
            .map(|p| format!("TG Gate · SOCKS5 · 127.0.0.1:{p}"))
            .unwrap_or_else(|| "TG Gate · прокси выключен".to_owned());
        let _ = self.icon.set_tooltip(Some(tooltip));
    }
}
