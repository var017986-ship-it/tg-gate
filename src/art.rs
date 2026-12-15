use eframe::egui::{self, *};
use std::f32::consts::TAU;

pub const BG: Color32 = rgb(14, 20, 29);
pub const TEXT: Color32 = rgb(236, 243, 250);
pub const SOFT: Color32 = rgb(157, 175, 195);
pub const MINT: Color32 = rgb(100, 233, 200);
pub const BLUE: Color32 = rgb(111, 194, 255);
pub const RED: Color32 = rgb(255, 154, 137);

pub const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub fn fonts(ctx: &Context) {
    let mut defs = FontDefinitions::default();
    let dir = std::env::var_os("WINDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "C:/Windows".into())
        .join("Fonts");
    let regular = FontFamily::Proportional;
    defs.families
        .insert(bold(), defs.families[&regular].clone());
    for (family, file) in [(regular, "segoeui.ttf"), (bold(), "seguisb.ttf")] {
        if let Ok(bytes) = std::fs::read(dir.join(file)) {
            defs.font_data
                .insert(file.into(), FontData::from_owned(bytes).into());
            defs.families
                .get_mut(&family)
                .unwrap()
                .insert(0, file.into());
        }
    }
    ctx.set_fonts(defs);
    ctx.options_mut(|opt| opt.zoom_with_keyboard = false);
    ctx.style_mut(|style| {
        style.visuals = Visuals::dark();
        style.visuals.selection.bg_fill = rgb(33, 103, 103);
        style.visuals.override_text_color = Some(TEXT);
        style.visuals.text_cursor.stroke = Stroke::new(1.6_f32, MINT);
        style.animation_time = 0.16;
    });
}

fn bold() -> FontFamily {
    FontFamily::Name("Semibold".into())
}
pub fn font(size: f32) -> FontId {
    FontId::new(size, bold())
}

pub fn label(p: &Painter, x: f32, y: f32, s: &str, size: f32, c: Color32) {
    p.text(
        pos2(x, y),
        Align2::LEFT_CENTER,
        s,
        FontId::proportional(size),
        c,
    );
}
pub fn heading(p: &Painter, x: f32, y: f32, s: &str, size: f32, c: Color32) {
    p.text(pos2(x, y), Align2::LEFT_CENTER, s, font(size), c);
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

#[derive(Clone, Copy)]
pub enum Glyph {
    Power,
    Plane,
    Clock,
    Cross,
    Minus,
    Link,
    Up,
    Down,
    Arrow,
    Copy,
    Back,
    Check,
}

pub fn symbol(p: &Painter, kind: Glyph, center: Pos2, r: f32, color: Color32) {
    let v = |x: f32, y: f32| center + vec2(x, y) * r;
    let stroke = Stroke::new((r * 0.165).max(1.35), color);
    let line = |pts: &[(f32, f32)]| {
        let path = pts.iter().map(|(x, y)| v(*x, *y)).collect::<Vec<_>>();
        p.add(Shape::line(path, stroke));
    };
    match kind {
        Glyph::Power => {
            let arc = (0..=32)
                .map(|i| {
                    let a = 0.65 + 4.983 * i as f32 / 32.;
                    v(a.sin() * 0.8, 0.07 - a.cos() * 0.8)
                })
                .collect();
            p.add(Shape::line(arc, stroke));
            line(&[(0., -0.98), (0., 0.04)]);
        }
        Glyph::Plane => {
            for shape in [
                vec![v(-1., -0.03), v(0.96, -0.85), v(-0.45, 0.28)],
                vec![v(-0.45, 0.28), v(0.96, -0.85), v(-0.28, 0.89)],
                vec![v(-0.28, 0.89), v(-0.21, 0.42), v(0.13, 0.58)],
                vec![v(-0.21, 0.42), v(0.96, -0.85), v(0.57, 0.89)],
            ]
            .into_iter()
            .zip([1., 0.72, 0.83, 1.])
            {
                p.add(Shape::convex_polygon(
                    shape.0,
                    color.gamma_multiply(shape.1),
                    Stroke::NONE,
                ));
            }
        }
        Glyph::Clock => {
            p.circle_stroke(center, r * 0.87, stroke);
            line(&[(0., -0.54), (0., 0.), (0.38, 0.24)]);
        }
        Glyph::Cross => {
            line(&[(-0.72, -0.72), (0.72, 0.72)]);
            line(&[(-0.72, 0.72), (0.72, -0.72)]);
        }
        Glyph::Minus => line(&[(-0.83, 0.), (0.83, 0.)]),
        Glyph::Link => {
            line(&[
                (-1., 0.05),
                (-0.54, 0.05),
                (-0.25, -0.79),
                (0.22, 0.85),
                (0.53, 0.05),
                (1., 0.05),
            ]);
        }
        Glyph::Up | Glyph::Down => {
            let d = if matches!(kind, Glyph::Up) { 1. } else { -1. };
            line(&[(0., 0.85 * d), (0., -0.85 * d)]);
            line(&[(-0.61, -0.24 * d), (0., -0.85 * d), (0.61, -0.24 * d)]);
        }
        Glyph::Arrow => {
            line(&[(-0.6, 0.6), (0.62, -0.62)]);
            line(&[(-0.56, -0.62), (0.62, -0.62), (0.62, 0.56)]);
        }
        Glyph::Copy => {
            p.rect_stroke(
                Rect::from_two_pos(v(-0.42, -0.4), v(0.77, 0.91)),
                1.6,
                stroke,
                StrokeKind::Middle,
            );
            line(&[
                (-0.8, 0.48),
                (-0.94, 0.48),
                (-0.94, -0.88),
                (0.26, -0.88),
                (0.26, -0.78),
            ]);
        }
        Glyph::Back => {
            line(&[(0.78, 0.), (-0.88, 0.)]);
            line(&[(-0.21, -0.67), (-0.88, 0.), (-0.21, 0.67)]);
        }
        Glyph::Check => line(&[(-0.85, 0.), (-0.25, 0.61), (0.85, -0.57)]),
    }
}

/// A family of projected loops forms the gate. The change in geometry is
/// driven by proxy state and only animates during a transition.
pub fn gate(p: &Painter, center: Pos2, enabled: f32) {
    let teal = rgb(62, 222, 193);
    let glow = |x: f32, y: f32, r: f32, tint: Color32| {
        let mut mesh = Mesh::default();
        let c = center + vec2(x, y);
        mesh.colored_vertex(c, tint);
        for i in 0..=64 {
            let a = i as f32 / 64. * TAU;
            mesh.colored_vertex(c + vec2(a.cos() * 1.23, a.sin()) * r, Color32::TRANSPARENT);
            if i > 0 {
                mesh.add_triangle(0, i, i + 1);
            }
        }
        p.add(Shape::mesh(mesh));
    };
    glow(
        -15.,
        12.,
        94.,
        rgb(20, 88, 112).gamma_multiply(0.45 + enabled * 0.36),
    );
    glow(24., -16., 80., teal.gamma_multiply(0.105 + enabled * 0.13));
    for i in 0..94 {
        let t = i as f32 * 2.4;
        let radius = 84. + (t * 11.83).sin().abs() * 38.;
        let c = center + vec2(t.cos() * radius * 1.1, t.sin() * radius * 0.77);
        let k = (t * 5.36).sin() * 0.5 + 0.5;
        p.circle_filled(c, 0.45 + k * 0.58, teal.gamma_multiply(0.12 + 0.35 * k));
    }
    for i in 0..56 {
        let t = i as f32 / 56. * TAU;
        let mut points = Vec::with_capacity(129);
        for j in 0..=128 {
            let a = j as f32 / 128. * TAU;
            let turn = 2. * a + t + enabled * 0.95;
            let radius = 65. + 16.0 * turn.cos() + 6. * (3. * a - 0.7 + t * 0.25).sin();
            let x = radius * a.cos();
            let y = radius * a.sin();
            let z = 24. * turn.sin() + 14. * (a * 2. + enabled).sin();
            let projected = 0.83 * x + 0.56 * z;
            points.push(center + vec2(0.80 * projected - 0.60 * y, 0.60 * projected + 0.80 * y));
        }
        let k = 0.5 + 0.5 * (t + 0.6).cos();
        let color = Color32::from_rgb(63, (152. + k * 84.) as u8, (244. - k * 51.) as u8);
        p.add(Shape::line(
            points,
            Stroke::new(
                0.82_f32,
                color.gamma_multiply((0.18 + 0.38 * k) * (0.87 + enabled * 0.4)),
            ),
        ));
    }
    let plane = egui::Color32::from_rgb((188. + enabled * 62.) as u8, 243, 244);
    symbol(
        p,
        Glyph::Plane,
        center + vec2(-1., 1. - 3. * enabled),
        22.,
        plane,
    );
}
