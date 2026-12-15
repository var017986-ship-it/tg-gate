use crate::{
    art::*,
    icon,
    proxy::Proxy,
    settings::{Settings, telegram_link},
    stats::Stats,
    tray::{Action, Tray},
};
use eframe::egui::{self, *};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winsafe::{HWND, co, prelude::*};

pub const SIZE: [f32; 2] = [584., 548.];
#[cfg(test)]
mod tests;
pub struct Gate {
    settings: Settings,
    proxy: Option<Proxy>,
    stats: Arc<Stats>,
    tray: Option<Tray>,
    logo: TextureHandle,
    hidden: std::rc::Rc<std::cell::Cell<bool>>,
    journal: bool,
    error: Option<String>,
    copied: Option<Instant>,
}

impl Gate {
    pub fn new(ctx: &Context, hidden: std::rc::Rc<std::cell::Cell<bool>>) -> Self {
        fonts(ctx);
        let logo = ctx.load_texture(
            "gate",
            ColorImage::from_rgba_unmultiplied([64, 64], &icon::rgba(64)),
            TextureOptions::LINEAR,
        );
        let tray = Tray::create(ctx).ok();
        let error = tray
            .is_none()
            .then(|| "Значок трея недоступен. Окно можно свернуть на панель задач.".into());
        Self {
            settings: Settings::load(),
            proxy: None,
            stats: Arc::default(),
            tray,
            logo,
            hidden,
            journal: false,
            error,
            copied: None,
        }
    }

    fn minimize(&mut self, ctx: &Context) {
        if self.tray.is_some() {
            self.hidden.set(true);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }

    fn show(&mut self, ctx: &Context) {
        self.hidden.set(false);
        for cmd in [
            ViewportCommand::Visible(true),
            ViewportCommand::Minimized(false),
            ViewportCommand::Focus,
        ] {
            ctx.send_viewport_cmd(cmd);
        }
        ctx.request_repaint();
    }

    pub fn notify(&self) -> Option<crate::tray::Notify> {
        self.tray.as_ref().map(|t| t.notify.clone())
    }

    pub fn toggle(&mut self) {
        self.error = None;
        if let Some(proxy) = self.proxy.take() {
            drop(proxy);
            self.stats.record("Прокси остановлен", false);
        } else if let Err(e) = self.start() {
            self.error = Some(e.clone());
            self.stats.record(e, true);
        }
        if let Some(tray) = &self.tray {
            tray.update(self.proxy.as_ref().map(|p| p.port));
        }
    }

    fn start(&mut self) -> Result<(), String> {
        let (port, worker) = self.settings.validate()?;
        let stats = Arc::new(Stats::default());
        let proxy = Proxy::start(port, worker, stats.clone()).map_err(|e| match e.kind() {
            std::io::ErrorKind::AddrInUse => format!("Порт {port} занят. Укажите другой порт."),
            std::io::ErrorKind::PermissionDenied => {
                format!("Нет доступа к порту {port}. Выберите другой порт.")
            }
            _ => format!(
                "Не удалось открыть порт {port}. Код ошибки {}",
                e.raw_os_error().unwrap_or_default()
            ),
        })?;
        self.settings.port = port.to_string();
        self.settings.worker = self.settings.worker.trim().to_owned();
        if self.settings.save().is_err() {
            self.error = Some("Не удалось сохранить настройки на диске.".into());
        }
        self.proxy = Some(proxy);
        self.stats = stats;
        Ok(())
    }

    fn open_telegram(&mut self) {
        if self.proxy.is_none() {
            self.toggle();
        }
        if let Some(proxy) = &self.proxy
            && HWND::NULL
                .ShellExecute(
                    "open",
                    &telegram_link(proxy.port),
                    None,
                    None,
                    co::SW::SHOWNORMAL,
                )
                .is_err()
        {
            self.error = Some("Не удалось открыть Telegram. Настройте SOCKS5 вручную.".into());
        }
    }

    fn titlebar(&mut self, ui: &mut Ui) {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let drag = ui.interact(rect(0., 0., 358., 56.), Id::new("titlebar"), Sense::drag());
        if drag.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        p.image(
            self.logo.id(),
            rect(26., 15., 26., 26.),
            rect(0., 0., 1., 1.),
            Color32::WHITE,
        );
        heading(&p, 62., 27., "TG Gate", 19., TEXT);
        label(&p, 142., 28., env!("CARGO_PKG_VERSION"), 12., SOFT);
        let journal = button(ui, "journal", rect(361., 11., 100., 34.), "Журнал событий");
        let (title, glyph) = if self.journal {
            ("Назад", Glyph::Back)
        } else {
            ("Журнал", Glyph::Clock)
        };
        let c = if journal.hovered() { TEXT } else { SOFT };
        p.rect_filled(
            journal.rect,
            9,
            rgb(27, 38, 51).gamma_multiply(if journal.hovered() { 1. } else { 0.56 }),
        );
        symbol(&p, glyph, pos2(382., 28.), 8., c);
        heading(&p, 398., 27.5, title, 13.5, c);
        if journal.clicked() {
            self.journal = !self.journal;
        }
        let minimize = button(ui, "minimize", rect(479., 8., 42., 40.), "Свернуть");
        let close = button(ui, "quit", rect(526., 8., 42., 40.), "Выйти из TG Gate");
        for (res, glyph, color) in [(&minimize, Glyph::Minus, TEXT), (&close, Glyph::Cross, RED)] {
            if res.hovered() {
                p.rect_filled(res.rect.shrink(2.), 8, color.gamma_multiply(0.10));
            }
            symbol(
                &p,
                glyph,
                res.rect.center(),
                8.,
                if res.hovered() { color } else { SOFT },
            );
        }
        if minimize.clicked() {
            self.minimize(&ctx);
        }
        minimize.on_hover_text(if self.tray.is_some() {
            "Свернуть в трей"
        } else {
            "Свернуть"
        });
        if close.clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        close.on_hover_text("Остановить прокси и выйти");
        p.hline(0.0..=584., 56., Stroke::new(1_f32, rgb(31, 43, 56)));
    }

    fn dashboard(&mut self, ui: &mut Ui) {
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let running = self.proxy.is_some();
        let (active, dcs, last_error) = {
            let s = self.stats.session();
            let dcs = s
                .active
                .keys()
                .map(|id| {
                    if *id == 203 {
                        "CDN".to_owned()
                    } else {
                        format!("DC{id}")
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            (
                s.active.values().sum::<usize>(),
                dcs,
                s.events
                    .front()
                    .filter(|e| e.error)
                    .map(|ev| ev.message.clone()),
            )
        };
        let enabled = ctx.animate_bool_with_time(Id::new("live"), running, 0.42);
        gate(&p, pos2(442., 157.), enabled);
        let (title, subtitle, color) = if !running {
            (
                "Защита выключена",
                "Локальный прокси остановлен".into(),
                SOFT,
            )
        } else if active == 0 {
            (
                "Прокси включён",
                "Ожидание Telegram".into(),
                rgb(255, 198, 120),
            )
        } else {
            ("Подключено", format!("WSS  ·  {dcs}"), MINT)
        };
        heading(&p, 27., 101., title, 28., TEXT);
        p.circle_filled(pos2(32., 137.), 4., color);
        label(
            &p,
            45.,
            136.,
            &subtitle,
            14.5,
            if active > 0 { MINT } else { SOFT },
        );
        let action = if running {
            "Отключить"
        } else {
            "Включить защиту"
        };
        let start = button(ui, "power", rect(27., 170., 232., 49.), action);
        let hover = ctx.animate_bool_responsive(Id::new("power-hover"), start.hovered());
        let base = if running { rgb(34, 54, 61) } else { MINT };
        let fg = if running { MINT } else { rgb(7, 40, 41) };
        let bg = if start.is_pointer_button_down_on() {
            base.gamma_multiply(0.85)
        } else {
            base.lerp_to_gamma(Color32::WHITE, 0.09 * hover)
        };
        p.rect_filled(start.rect, 14, bg);
        let shift = if running { 22. } else { 0. };
        symbol(&p, Glyph::Power, pos2(59. + shift, 194.5), 10., fg);
        heading(&p, 80. + shift, 194., action, 16.5, fg);
        if start.clicked() {
            self.toggle();
        }
        let (up, down) = self.stats.bytes();
        p.rect_filled(rect(26., 254., 532., 83.), 14, rgb(24, 34, 46));
        for x in [203., 380.] {
            p.vline(x, 273.0..=318., Stroke::new(1_f32, rgb(46, 60, 74)));
        }
        for (x, name, glyph, color, value) in [
            (
                47.,
                "Соединения",
                Glyph::Link,
                rgb(170, 163, 255),
                active.to_string(),
            ),
            (224., "Отправлено", Glyph::Up, MINT, traffic(up)),
            (401., "Получено", Glyph::Down, BLUE, traffic(down)),
        ] {
            symbol(&p, glyph, pos2(x + 8., 278.), 8.5, color);
            label(&p, x + 24., 277., name, 14., SOFT);
            heading(&p, x, 307., &value, 21., TEXT);
        }
        label(&p, 28., 365., "Локальный порт", 14., TEXT);
        label(&p, 188., 365., "Cloudflare Worker", 14., TEXT);
        label(&p, 307., 365., "·  необязательно", 14., SOFT);
        let port = edit(
            ui,
            rect(26., 382., 144., 43.),
            &mut self.settings.port,
            "1080",
            5,
            running,
        );
        let worker = edit(
            ui,
            rect(186., 382., 372., 43.),
            &mut self.settings.worker,
            "example.workers.dev",
            512,
            running,
        );
        if port.changed() || worker.changed() {
            self.error = None;
            self.copied = None;
        }
        if running {
            port.on_hover_text("Для изменения порта отключите прокси.");
            worker.on_hover_text("Для изменения адреса отключите прокси.");
        } else {
            worker.on_hover_text("Резервный маршрут. Используйте только доверенный Worker.");
        }
        let launch = button(
            ui,
            "telegram",
            rect(26., 447., 532., 48.),
            "Подключить в Telegram",
        );
        let t = ctx.animate_bool_responsive(Id::new("launch-hover"), launch.hovered());
        p.rect_filled(
            launch.rect,
            12,
            rgb(25, 46, 66).lerp_to_gamma(rgb(32, 64, 92), t),
        );
        symbol(&p, Glyph::Plane, pos2(188., 471.), 10., BLUE);
        heading(&p, 209., 470.5, "Подключить в Telegram", 16., BLUE);
        symbol(
            &p,
            Glyph::Arrow,
            pos2(533. + t * 1.5, 471. - t * 1.5),
            9.,
            BLUE,
        );
        if launch.clicked() {
            self.open_telegram();
        }
        if !running {
            launch.on_hover_text("Включить прокси и открыть настройки в Telegram Desktop");
        }
        let issue = self
            .error
            .as_ref()
            .or(last_error.as_ref().filter(|_| running && active == 0));
        if let Some(e) = issue {
            label(&p, 27., 520., e, 13.5, RED);
        } else {
            let endpoint = format!("127.0.0.1:{}", self.settings.port.trim());
            let copy = button(
                ui,
                "copy",
                rect(22., 502., 221., 36.),
                "Копировать адрес прокси",
            );
            let copied = self
                .copied
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2));
            if copy.clicked() {
                ctx.copy_text(endpoint.clone());
                self.copied = Some(Instant::now());
                ctx.request_repaint_after(Duration::from_secs(2));
            }
            let color = if copied || copy.hovered() { MINT } else { SOFT };
            let text = if copied {
                "Адрес скопирован".into()
            } else {
                format!("SOCKS5   {endpoint}")
            };
            label(&p, 27., 520., &text, 13.5, color);
            symbol(
                &p,
                if copied { Glyph::Check } else { Glyph::Copy },
                pos2(200., 520.),
                7.,
                color,
            );
            copy.on_hover_text("Копировать адрес");
            let right = if running {
                format!("Время работы   {}", duration(self.stats.started.elapsed()))
            } else {
                "Только для Telegram".into()
            };
            p.text(
                pos2(556., 520.),
                Align2::RIGHT_CENTER,
                right,
                FontId::proportional(13.5),
                SOFT,
            );
        }
    }

    fn events(&mut self, ui: &mut Ui) {
        let p = ui.painter();
        heading(p, 26., 93., "Журнал событий", 25., TEXT);
        label(p, 27., 128., "Время от запуска прокси", 14., SOFT);
        let stats = self.stats.session();
        if stats.events.is_empty() {
            p.text(
                pos2(292., 286.),
                Align2::CENTER_CENTER,
                "Здесь появятся подключения к Telegram",
                FontId::proportional(16.),
                SOFT,
            );
            return;
        }
        let mut list = ui.new_child(UiBuilder::new().max_rect(rect(24., 151., 536., 377.)));
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                for event in &stats.events {
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
                    let p = ui.painter();
                    let y = r.center().y;
                    p.hline(r.x_range(), r.top(), Stroke::new(1_f32, rgb(35, 47, 60)));
                    label(p, 28., y, &duration(event.elapsed), 13., SOFT);
                    p.circle_filled(pos2(107., y), 3., if event.error { RED } else { MINT });
                    label(
                        p,
                        121.,
                        y,
                        &event.message,
                        14.,
                        if event.error { RED } else { TEXT },
                    );
                }
            });
    }
}

impl eframe::App for Gate {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Some(action) = self
            .tray
            .as_ref()
            .and_then(|tray| tray.events.try_recv().ok())
        {
            match action {
                Action::Show => self.show(ctx),
                #[cfg(test)]
                Action::Hide => self.minimize(ctx),
                Action::Exit => ctx.send_viewport_cmd(ViewportCommand::Close),
                Action::Toggle => {
                    self.toggle();
                    if self.hidden.get() || self.error.is_some() {
                        self.show(ctx);
                    }
                }
            }
        }
        if self.hidden.get() {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.journal = false;
        }
        CentralPanel::default()
            .frame(Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                self.titlebar(ui);
                if self.journal {
                    self.events(ui);
                } else {
                    self.dashboard(ui);
                }
            });
        if self.proxy.is_some() {
            ctx.request_repaint_after(Duration::from_millis(450));
        }
    }
}

fn duration(d: Duration) -> String {
    let n = d.as_secs();
    format!("{:02}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
}

fn traffic(bytes: u64) -> String {
    let mut n = bytes as f64;
    let mut unit = "Б";
    for next in ["КБ", "МБ", "ГБ", "ТБ"] {
        if n < 1024. {
            break;
        }
        n /= 1024.;
        unit = next;
    }
    if unit == "Б" {
        format!("{bytes} Б")
    } else {
        format!("{n:.1} {unit}").replace('.', ",")
    }
}

fn button(ui: &mut Ui, id: &str, r: Rect, name: &str) -> Response {
    let res = ui
        .interact(r, Id::new(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    res.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, name));
    if res.has_focus() {
        ui.painter().rect_stroke(
            r.expand(2.),
            12,
            Stroke::new(1.5_f32, MINT),
            StrokeKind::Outside,
        );
    }
    res
}

fn edit(
    ui: &mut Ui,
    r: Rect,
    text: &mut String,
    hint: &str,
    limit: usize,
    locked: bool,
) -> Response {
    let painter = ui.painter();
    painter.rect_filled(r, 10, rgb(21, 30, 42));
    let input = TextEdit::singleline(text)
        .char_limit(limit)
        .frame(false)
        .interactive(!locked)
        .hint_text(RichText::new(hint).color(rgb(130, 150, 170)))
        .font(FontId::proportional(15.5))
        .text_color(if locked { SOFT } else { TEXT })
        .margin(Margin::symmetric(13, 0))
        .vertical_align(Align::Center)
        .min_size(r.size())
        .desired_width(r.width() - 26.);
    let res = ui.place(r, input);
    let color = if res.has_focus() && !locked {
        MINT
    } else if res.hovered() && !locked {
        SOFT
    } else {
        rgb(46, 61, 77)
    };
    ui.painter()
        .rect_stroke(r, 10, Stroke::new(1_f32, color), StrokeKind::Inside);
    res
}
