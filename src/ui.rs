//! Look of the editor: colours, fonts, toolbar icons, and small layout helpers that follow
//! the interface direction (right to left in Arabic).
use crate::i18n::{rtl, tr};
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Layout, Response, Stroke, TextStyle, Ui, Vec2};
use std::sync::Arc;
use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Transform};

pub struct Pal {
    pub panel: Color32, pub panel2: Color32, pub canvas: Color32, pub text: Color32, pub text2: Color32,
    pub accent: Color32, pub border: Color32, pub danger: Color32, pub card: Color32,
}
pub fn pal(dark: bool) -> Pal {
    if dark {
        Pal { panel: Color32::from_rgb(36, 38, 42), panel2: Color32::from_rgb(44, 47, 52), canvas: Color32::from_rgb(25, 26, 29), text: Color32::from_rgb(226, 228, 232),
              text2: Color32::from_rgb(160, 166, 176), accent: Color32::from_rgb(92, 141, 240), border: Color32::from_rgb(58, 62, 69), danger: Color32::from_rgb(240, 120, 110), card: Color32::from_rgb(46, 49, 55) }
    } else {
        Pal { panel: Color32::from_rgb(246, 247, 249), panel2: Color32::from_rgb(236, 238, 242), canvas: Color32::from_rgb(226, 229, 234), text: Color32::from_rgb(36, 40, 47),
              text2: Color32::from_rgb(98, 106, 118), accent: Color32::from_rgb(37, 99, 235), border: Color32::from_rgb(214, 218, 224), danger: Color32::from_rgb(200, 50, 40), card: Color32::WHITE }
    }
}

fn visuals(dark: bool) -> egui::Visuals {
    let p = pal(dark);
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.panel;
    v.window_fill = if dark { Color32::from_rgb(40, 42, 47) } else { Color32::WHITE };
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = CornerRadius::same(8);
    v.extreme_bg_color = if dark { Color32::from_rgb(28, 29, 32) } else { Color32::WHITE };
    v.faint_bg_color = p.panel2;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = if dark { Color32::from_rgb(45, 72, 128) } else { Color32::from_rgb(219, 231, 253) };
    v.selection.stroke = Stroke::new(1.0_f32, if dark { Color32::from_rgb(170, 200, 255) } else { Color32::from_rgb(29, 78, 196) });
    let r = CornerRadius::same(6);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.panel; w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border); w.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text); w.noninteractive.corner_radius = r;
    let btn = if dark { Color32::from_rgb(50, 53, 59) } else { Color32::WHITE };
    w.inactive.bg_fill = if dark { Color32::from_rgb(66, 70, 78) } else { Color32::from_rgb(218, 222, 229) }; w.inactive.weak_bg_fill = btn; w.inactive.bg_stroke = Stroke::new(1.0_f32, p.border); w.inactive.fg_stroke = Stroke::new(1.0_f32, p.text); w.inactive.corner_radius = r;
    let hov = if dark { Color32::from_rgb(60, 64, 71) } else { Color32::from_rgb(238, 242, 250) };
    w.hovered.bg_fill = hov; w.hovered.weak_bg_fill = hov; w.hovered.bg_stroke = Stroke::new(1.0_f32, if dark { Color32::from_rgb(88, 94, 104) } else { Color32::from_rgb(176, 190, 214) });
    w.hovered.fg_stroke = Stroke::new(1.5_f32, p.text); w.hovered.corner_radius = r; w.hovered.expansion = 0.0;
    let act = if dark { Color32::from_rgb(70, 75, 83) } else { Color32::from_rgb(222, 230, 247) };
    w.active.bg_fill = act; w.active.weak_bg_fill = act; w.active.bg_stroke = Stroke::new(1.0_f32, p.accent); w.active.fg_stroke = Stroke::new(1.5_f32, p.text); w.active.corner_radius = r; w.active.expansion = 0.0;
    w.open.bg_fill = act; w.open.weak_bg_fill = act; w.open.corner_radius = r; w.open.fg_stroke = Stroke::new(1.0_f32, p.text);
    v.window_shadow = egui::epaint::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(if dark { 90 } else { 40 }) };
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(if dark { 80 } else { 30 }) };
    v.slider_trailing_fill = true;
    v
}
pub fn apply_theme(ctx: &egui::Context, pref: &str) {
    for (t, dark) in [(egui::Theme::Light, false), (egui::Theme::Dark, true)] {
        ctx.set_visuals_of(t, visuals(dark));
        ctx.style_mut_of(t, |s| {
            s.spacing.item_spacing = Vec2::new(8.0, 7.0);
            s.spacing.button_padding = Vec2::new(10.0, 5.0);
            s.spacing.interact_size = Vec2::new(36.0, 28.0);
            s.spacing.slider_width = 125.0;
            s.spacing.combo_width = 160.0;
            s.spacing.menu_margin = egui::Margin::same(6);
            s.spacing.window_margin = egui::Margin::same(16);
            s.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
            s.text_styles.insert(TextStyle::Button, FontId::proportional(14.5));
            s.text_styles.insert(TextStyle::Small, FontId::proportional(12.5));
            s.text_styles.insert(TextStyle::Heading, FontId::new(19.0, FontFamily::Name("bold".into())));
            s.text_styles.insert(TextStyle::Monospace, FontId::monospace(13.5));
        });
    }
    ctx.set_theme(match pref { "dark" => egui::ThemePreference::Dark, "light" => egui::ThemePreference::Light, _ => egui::ThemePreference::System });
}

/// Segoe UI on Windows (with Arabic from the system fonts), DejaVu elsewhere
pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dirs: Vec<std::path::PathBuf> = {
        let mut v = Vec::new();
        if let Ok(w) = std::env::var("WINDIR") { v.push(std::path::PathBuf::from(w).join("Fonts")); }
        v.push("C:\\Windows\\Fonts".into());
        v.push("/usr/share/fonts/truetype/dejavu".into());
        v
    };
    let load = |names: &[&str]| -> Option<Vec<u8>> {
        for d in &dirs { for n in names { if let Ok(b) = std::fs::read(d.join(n)) { return Some(b); } } }
        None
    };
    let mut regular = Vec::new(); let mut bold = Vec::new();
    for (key, names, is_bold) in [
        ("ui", &["segoeui.ttf", "DejaVuSans.ttf"][..], false),
        ("ui_bold", &["seguisb.ttf", "segoeuib.ttf", "DejaVuSans-Bold.ttf"][..], true),
        ("ar", &["tahoma.ttf", "arial.ttf"][..], false),
        ("ar_bold", &["tahomabd.ttf", "arialbd.ttf"][..], true),
    ] {
        if let Some(b) = load(names) {
            fonts.font_data.insert(key.into(), Arc::new(FontData::from_owned(b)));
            if is_bold { bold.push(key.to_string()); } else { regular.push(key.to_string()); }
        }
    }
    let fam = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut prop = regular.clone(); prop.extend(fam.iter().cloned());
    let mut b = bold.clone(); b.extend(regular.iter().cloned()); b.extend(fam.iter().cloned());
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(FontFamily::Name("bold".into()), b);
    ctx.set_fonts(fonts);
}
pub fn bold(size: f32) -> FontId { FontId::new(size, FontFamily::Name("bold".into())) }

// ------------------------------------------------------------------ toolbar icons (24 unit grid, drawn at 48 px)
fn parse(d: &str) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    // tokens: command letters and numbers ("M4 9" and "M 4 9" both work)
    let mut toks: Vec<String> = Vec::new();
    for c in d.chars() {
        if c.is_ascii_alphabetic() { toks.push(c.to_string()); toks.push(String::new()); }
        else if c.is_whitespace() || c == ',' { toks.push(String::new()); }
        else { if let Some(l) = toks.last_mut() { l.push(c); } else { toks.push(c.to_string()); } }
    }
    let t: Vec<&str> = toks.iter().map(|s| s.as_str()).filter(|s| !s.is_empty()).collect();
    let mut i = 0;
    let num = |i: &mut usize| -> f32 { let v = t.get(*i).and_then(|s| s.parse().ok()).unwrap_or(0.0); *i += 1; v };
    while i < t.len() {
        let c = t[i]; i += 1;
        match c {
            "M" => { let (x, y) = (num(&mut i), num(&mut i)); pb.move_to(x, y); }
            "L" => { let (x, y) = (num(&mut i), num(&mut i)); pb.line_to(x, y); }
            "Q" => { let (a, b, x, y) = (num(&mut i), num(&mut i), num(&mut i), num(&mut i)); pb.quad_to(a, b, x, y); }
            "C" => { let (a, b, c2, d2, x, y) = (num(&mut i), num(&mut i), num(&mut i), num(&mut i), num(&mut i), num(&mut i)); pb.cubic_to(a, b, c2, d2, x, y); }
            "Z" => pb.close(),
            "R" => { let (x, y, w, h, r) = (num(&mut i), num(&mut i), num(&mut i), num(&mut i), num(&mut i)); rrect(&mut pb, x, y, w, h, r); }
            "O" => { let (x, y, r) = (num(&mut i), num(&mut i), num(&mut i)); if let Some(c) = tiny_skia::PathBuilder::from_circle(x, y, r) { pb.push_path(&c); } }
            _ => {}
        }
    }
    pb.finish()
}
fn rrect(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let k = 0.5523 * r;
    pb.move_to(x + r, y); pb.line_to(x + w - r, y); pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r); pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h); pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r); pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y); pb.close();
}
/// (name, stroked path, filled path)
pub const ICONS: &[(&str, &str, &str)] = &[
    ("region", "M4 9 L4 5 L8 5 M16 5 L20 5 L20 9 M20 15 L20 19 L16 19 M8 19 L4 19 L4 15 M12 9.5 L12 14.5 M9.5 12 L14.5 12", ""),
    ("full", "R 3 4 18 12 2 M8 20 L16 20 M12 16 L12 20", ""),
    ("window", "R 3 4 18 16 2 M3 9 L21 9", "O 6 6.5 0.9 O 8.8 6.5 0.9"),
    ("scroll", "R 5 3 14 18 2.5 M9 9 L12 12 L15 9 M9 13 L12 16 L15 13", ""),
    ("timer", "O 12 13.5 7.5 M12 9.5 L12 13.5 L14.5 15.5 M9.5 3 L14.5 3", ""),
    ("open", "M3 7 L3 18 Q3 19 4 19 L20 19 Q21 19 21 18 L21 9.5 Q21 8.5 20 8.5 L11.5 8.5 L9.5 5.5 L4 5.5 Q3 5.5 3 6.5 Z", ""),
    ("paste", "R 5 4.5 14 16.5 2 R 9 2.5 6 4 1 M9 12 L15 12 M9 16 L13 16", ""),
    ("save", "M5 3.5 L16 3.5 L20.5 8 L20.5 19 Q20.5 20.5 19 20.5 L5 20.5 Q3.5 20.5 3.5 19 L3.5 5 Q3.5 3.5 5 3.5 Z M7.5 3.5 L7.5 8 L14.5 8 L14.5 3.5 M7 20.5 L7 14 L17 14 L17 20.5", ""),
    ("saveas", "M12 3.5 L12 14.5 M7.5 10 L12 14.5 L16.5 10 M4 16.5 L4 20 L20 20 L20 16.5", ""),
    ("saveall", "M12 3.5 L21 8 L12 12.5 L3 8 Z M3 12 L12 16.5 L21 12 M3 16 L12 20.5 L21 16", ""),
    ("copy", "R 8.5 8.5 12.5 12.5 2 M5 15.5 L4.5 15.5 Q3 15.5 3 14 L3 4.5 Q3 3 4.5 3 L14 3 Q15.5 3 15.5 4.5 L15.5 5", ""),
    ("undo", "M8.5 13.5 L4 9 L8.5 4.5 M4 9 L14.5 9 Q20 9 20 14.25 Q20 19.5 14.5 19.5 L10.5 19.5", ""),
    ("redo", "M15.5 13.5 L20 9 L15.5 4.5 M20 9 L9.5 9 Q4 9 4 14.25 Q4 19.5 9.5 19.5 L13.5 19.5", ""),
    ("image", "R 3 3 18 18 2.5 M21 15 L16 10 L5 21", "O 9 9 2"),
    ("merge", "R 3 5 7.5 14 1.5 R 13.5 5 7.5 14 1.5", ""),
    ("settings", "O 12 12 3 M12 2.5 L12 5 M12 19 L12 21.5 M2.5 12 L5 12 M19 12 L21.5 12 M5.3 5.3 L7.05 7.05 M16.95 16.95 L18.7 18.7 M5.3 18.7 L7.05 16.95 M16.95 7.05 L18.7 5.3 O 12 12 7", ""),
    ("sun", "O 12 12 4 M12 2.5 L12 4.5 M12 19.5 L12 21.5 M2.5 12 L4.5 12 M19.5 12 L21.5 12 M5.3 5.3 L6.7 6.7 M17.3 17.3 L18.7 18.7 M5.3 18.7 L6.7 17.3 M17.3 6.7 L18.7 5.3", ""),
    ("moon", "M20.5 14 C19 18.5 13.5 21 9 19 C4.5 17 2.5 11.5 4.5 7 C5.5 5 7.5 3.5 10 3 C7.5 6.5 8.5 12 12.5 14.5 C15 16 18 15.8 20.5 14 Z", ""),
    ("chevron", "M7 10 L12 15 L17 10", ""),
    ("close", "M7 7 L17 17 M17 7 L7 17", ""),
    ("plus", "M12 6 L12 18 M6 12 L18 12", ""),
    ("minus", "M6 12 L18 12", ""),
    ("fit", "M4 9 L4 4 L9 4 M15 4 L20 4 L20 9 M20 15 L20 20 L15 20 M9 20 L4 20 L4 15", ""),
    ("resize", "M14 4 L20 4 L20 10 M10 20 L4 20 L4 14 M20 4 L13.5 10.5 M4 20 L10.5 13.5", ""),
    ("canvas", "R 7 7 10 10 1 M3 6 L3 3 L6 3 M18 3 L21 3 L21 6 M21 18 L21 21 L18 21 M6 21 L3 21 L3 18", ""),
    ("border", "R 3 3 18 18 3 R 7 7 10 10 1", ""),
    ("watermark", "M12 3 Q18.5 10 18.5 14 Q18.5 20.5 12 20.5 Q5.5 20.5 5.5 14 Q5.5 10 12 3 Z", ""),
    ("caption", "R 3 3 18 11 2 M5 18 L19 18 M8 21.5 L16 21.5", ""),
    ("rotate", "M20 12 Q20 20 12 20 Q4 20 4 12 Q4 4 12 4 L16 4 M13.5 1.5 L16 4 L13.5 6.5", ""),
    ("eraser", "M8 20.5 L3.5 16 L14 5.5 L20.5 12 L12 20.5 Z M3.5 20.5 L20.5 20.5 M9 10.5 L15.5 17", ""),
    ("check", "M5 12.5 L10 17.5 L19 7", ""),
    ("warn", "M12 3.5 L21.5 20 L2.5 20 Z M12 10 L12 14", "O 12 17 1"),
    ("keyboard", "R 2.5 6 19 12 2 M6.5 14.5 L17.5 14.5", "O 7 10 0.9 O 10.3 10 0.9 O 13.7 10 0.9 O 17 10 0.9"),
    ("language", "O 12 12 9 M3 12 L21 12 M12 3 Q16.5 7.5 16.5 12 Q16.5 16.5 12 21 Q7.5 16.5 7.5 12 Q7.5 7.5 12 3", ""),
    ("help", "O 12 12 9 M9.3 9.3 Q9.3 6.6 12 6.6 Q14.7 6.6 14.7 9.1 Q14.7 10.9 12.9 11.8 Q12 12.3 12 13.6 L12 14.2", "O 12 17.4 1.1"),
    ("print", "M7 8.5 L7 3.5 L17 3.5 L17 8.5 M7 17.5 L4.5 17.5 Q3.5 17.5 3.5 16.5 L3.5 9.5 Q3.5 8.5 4.5 8.5 L19.5 8.5 Q20.5 8.5 20.5 9.5 L20.5 16.5 Q20.5 17.5 19.5 17.5 L17 17.5 R 7 14 10 7 0.5", ""),
    ("folder", "M3 7 L3 18 Q3 19 4 19 L20 19 Q21 19 21 18 L21 9.5 Q21 8.5 20 8.5 L11.5 8.5 L9.5 5.5 L4 5.5 Q3 5.5 3 6.5 Z", ""),
];
pub fn draw_icon(name: &str, col: [u8; 4]) -> Option<Pixmap> {
    let (_, st, fi) = ICONS.iter().find(|(n, _, _)| *n == name)?;
    let mut pm = Pixmap::new(48, 48)?;
    let mut p = Paint::default(); p.set_color_rgba8(col[0], col[1], col[2], col[3]); p.anti_alias = true;
    let tf = Transform::from_scale(2.0, 2.0);
    if let Some(path) = parse(st) {
        let s = tiny_skia::Stroke { width: 1.7, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        pm.stroke_path(&path, &p, &s, tf, None);
    }
    if !fi.is_empty() { if let Some(path) = parse(fi) { pm.fill_path(&path, &p, FillRule::Winding, tf, None); } }
    Some(pm)
}

// ------------------------------------------------------------------ direction-aware helpers
/// A row of widgets that starts on the right in Arabic
pub fn row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if rtl() { let sz = Vec2::new(ui.available_size_before_wrap().x, ui.spacing().interact_size.y); ui.allocate_ui_with_layout(sz, Layout::right_to_left(egui::Align::Center), add).inner } else { ui.horizontal(add).inner }
}
pub fn row_wrapped<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if rtl() { let sz = Vec2::new(ui.available_size_before_wrap().x, ui.spacing().interact_size.y); ui.allocate_ui_with_layout(sz, Layout::right_to_left(egui::Align::Center).with_main_wrap(true), add).inner } else { ui.horizontal_wrapped(add).inner }
}
/// Column whose content hugs the start side
pub fn column<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.with_layout(Layout::top_down(if rtl() { egui::Align::Max } else { egui::Align::Min }), add).inner
}
pub fn section(ui: &mut Ui, title: &str, p: &Pal) {
    ui.add_space(10.0);
    ui.label(egui::RichText::new(title).font(bold(13.0)).color(p.text2));
    ui.add_space(1.0);
}
/// checkbox with its text on the reading side
pub fn check(ui: &mut Ui, v: &mut bool, text: &str) -> bool {
    if !rtl() { return ui.checkbox(v, text).changed(); }
    let mut changed = false;
    row(ui, |ui| {
        let r = ui.add(egui::Checkbox::without_text(v));
        changed |= r.changed();
        if ui.add(egui::Label::new(text).sense(egui::Sense::click())).clicked() { *v = !*v; changed = true; }
    });
    changed
}
pub fn slider<N: egui::emath::Numeric>(ui: &mut Ui, label: &str, v: &mut N, range: std::ops::RangeInclusive<N>) -> bool {
    let mut changed = false;
    row(ui, |ui| {
        ui.label(label);
        if rtl() {
            // egui's slider is drawn left to right; give it its own left-to-right box
            let r2 = range.clone();
            changed |= ui.add_sized([150.0, 22.0], egui::Slider::new(v, range).show_value(false)).changed();
            changed |= ui.add(egui::DragValue::new(v).range(r2).speed(0.5)).changed();
        } else { changed = ui.add(egui::Slider::new(v, range)).changed(); }
    });
    changed
}
/// A row of mutually exclusive choices
pub fn seg<T: PartialEq + Copy>(ui: &mut Ui, cur: &mut T, opts: &[(T, &str)]) -> bool {
    let mut changed = false;
    row_wrapped(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (v, l) in opts { if ui.add(egui::Button::new(*l).selected(*cur == *v)).clicked() && *cur != *v { *cur = *v; changed = true; } }
    });
    changed
}
pub fn primary(ui: &mut Ui, text: &str, p: &Pal) -> Response {
    ui.add(egui::Button::new(egui::RichText::new(text).color(Color32::WHITE)).fill(p.accent).stroke(Stroke::NONE).min_size(Vec2::new(90.0, 30.0)))
}
/// A number with - and + buttons beside it (and typing still works)
pub fn stepper<N: egui::emath::Numeric + std::ops::Add<Output = N> + std::ops::Sub<Output = N>>(ui: &mut Ui, v: &mut N, range: std::ops::RangeInclusive<N>, step: N) -> bool {
    let (lo, hi) = (*range.start(), *range.end());
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let b = |ui: &mut Ui, t: &str, en: bool| ui.add_enabled(en, egui::Button::new(egui::RichText::new(t).strong()).min_size(Vec2::new(24.0, 22.0))).clicked();
        if b(ui, "-", *v > lo) { let n = *v - step; *v = if n < lo { lo } else { n }; changed = true; }
        changed |= ui.add(egui::DragValue::new(v).range(range).speed(step.to_f64() * 0.2)).changed();
        if b(ui, "+", *v < hi) { let n = *v + step; *v = if n > hi { hi } else { n }; changed = true; }
    });
    changed
}
/// A button whose label also shows its key, in a lighter colour ("Apply  Enter", "Cancel  Esc")
fn keyed(ui: &Ui, text: &str, key: &str, color: Color32) -> egui::text::LayoutJob {
    let font = TextStyle::Button.resolve(ui.style());
    let mut job = egui::text::LayoutJob::default();
    let (a, b) = if crate::i18n::rtl() { (key, text) } else { (text, key) };
    let dim = color.gamma_multiply(0.6);
    job.append(a, 0.0, egui::TextFormat { font_id: if a == key { FontId::proportional(font.size - 2.0) } else { font.clone() }, color: if a == key { dim } else { color }, valign: egui::Align::Center, ..Default::default() });
    job.append(b, 10.0, egui::TextFormat { font_id: if b == key { FontId::proportional(font.size - 2.0) } else { font.clone() }, color: if b == key { dim } else { color }, valign: egui::Align::Center, ..Default::default() });
    job
}
/// The main button of a window: also pressed by Enter (when no box or button has the keyboard)
pub fn primary_key(ui: &mut Ui, text: &str, p: &Pal, enter: bool, enabled: bool) -> bool {
    let job = keyed(ui, text, "Enter", Color32::WHITE);
    let r = ui.add_enabled(enabled, egui::Button::new(job).fill(p.accent).stroke(Stroke::NONE).min_size(Vec2::new(90.0, 30.0)));
    enabled && (r.clicked() || enter)
}
/// Cancel or close: Esc does the same
pub fn cancel_key(ui: &mut Ui, text: &str) -> Response {
    let c = ui.visuals().widgets.inactive.fg_stroke.color;
    let job = keyed(ui, text, "Esc", c);
    ui.add(egui::Button::new(job).min_size(Vec2::new(80.0, 30.0)))
}
pub fn button(ui: &mut Ui, text: &str) -> Response { ui.add(egui::Button::new(text).min_size(Vec2::new(80.0, 30.0))) }
/// Paragraph that wraps correctly in Arabic (each line is shaped separately)
pub fn para(ui: &mut Ui, key: &'static str, color: Color32) { para_text(ui, crate::i18n::raw(key), color) }
/// Paragraph of any text that wraps correctly in Arabic
pub fn para_text(ui: &mut Ui, text: &str, color: Color32) {
    if !rtl() { ui.label(egui::RichText::new(text).color(color)); return; }
    let width = ui.available_width().max(60.0);
    let font = TextStyle::Body.resolve(ui.style());
    for logical in text.split('\n') {
        let mut line = String::new();
        let mut lines = Vec::new();
        for w in logical.split(' ') {
            let try_line = if line.is_empty() { w.to_string() } else { format!("{} {}", line, w) };
            let vis = crate::i18n::vis(&try_line);
            let wpx = ui.fonts_mut(|f| f.layout_no_wrap(vis, font.clone(), color).size().x);
            if wpx > width && !line.is_empty() { lines.push(std::mem::take(&mut line)); line = w.to_string(); } else { line = try_line; }
        }
        if !line.is_empty() { lines.push(line); }
        for l in lines { ui.label(egui::RichText::new(crate::i18n::vis(&l)).color(color)); }
    }
}
/// Grids are laid out left to right whatever the interface direction
pub fn grid_box<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| ui.vertical(|ui| { ui.spacing_mut().button_padding = Vec2::new(4.0, 4.0); add(ui) }).inner).inner
}
/// tooltip text
pub fn tip(r: Response, key: &'static str) -> Response { r.on_hover_text(tr(key)) }

/// Where a window first opens: at `align` of the window area, moved by `off`. The window can then be
/// dragged anywhere by its title, to see what is behind it.
pub fn spot(ctx: &egui::Context, align: egui::Align2, off: [f32; 2]) -> egui::Pos2 {
    align.pos_in_rect(&ctx.content_rect()) + Vec2::new(off[0], off[1])
}
