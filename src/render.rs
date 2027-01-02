//! Draws a document (base image + annotations) into a pixmap with tiny-skia.
use crate::obj::*;
use crate::text;
use eframe::egui::{pos2, Pos2, Rect, Vec2};
use image::RgbaImage;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tiny_skia::*;

// ------------------------------------------------------------------ conversions
pub fn image_to_pixmap(img: &RgbaImage) -> Pixmap {
    let mut pm = Pixmap::new(img.width().max(1), img.height().max(1)).unwrap();
    let d = pm.data_mut();
    for (i, p) in img.pixels().enumerate() {
        let a = p[3] as u32;
        d[i * 4] = ((p[0] as u32 * a + 127) / 255) as u8;
        d[i * 4 + 1] = ((p[1] as u32 * a + 127) / 255) as u8;
        d[i * 4 + 2] = ((p[2] as u32 * a + 127) / 255) as u8;
        d[i * 4 + 3] = p[3];
    }
    pm
}
pub fn pixmap_to_image(pm: &Pixmap) -> RgbaImage {
    let mut img = RgbaImage::new(pm.width(), pm.height());
    for (i, px) in pm.pixels().iter().enumerate() {
        let c = px.demultiply();
        img.as_mut()[i * 4..i * 4 + 4].copy_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    img
}
fn color(c: Rgba, opacity: f32) -> Color { Color::from_rgba8(c.0[0], c.0[1], c.0[2], (c.0[3] as f32 * opacity).round() as u8) }
fn paint(c: Rgba, opacity: f32) -> Paint<'static> { let mut p = Paint::default(); p.set_color(color(c, opacity)); p.anti_alias = true; p }

// ------------------------------------------------------------------ text layout cache
type Key = (String, String, bool, u32, u8, i32, u32);
fn layout_cache() -> &'static Mutex<HashMap<Key, Arc<text::Layout>>> { static C: OnceLock<Mutex<HashMap<Key, Arc<text::Layout>>>> = OnceLock::new(); C.get_or_init(|| Mutex::new(HashMap::new())) }
pub fn text_layout(s: &str, font: &str, bold: bool, size: f32) -> Arc<text::Layout> { text_layout_fx(s, font, bold, size, &TextFx::default()) }
pub fn text_layout_fx(s: &str, font: &str, bold: bool, size: f32, fx: &TextFx) -> Arc<text::Layout> {
    let k = (s.to_string(), font.to_string(), bold, (size * 10.0) as u32, fx.align, (fx.letter * 1000.0) as i32, (fx.line * 100.0) as u32);
    let mut c = layout_cache().lock().unwrap();
    if let Some(l) = c.get(&k) { return l.clone(); }
    if c.len() > 400 { c.clear(); }
    let l = Arc::new(text::layout_fx(s, font, bold, size, fx.align, fx.letter, fx.line));
    c.insert(k, l.clone());
    l
}
/// Size of a text object (used for selection boxes)
pub fn text_size(o: &Obj) -> Option<Vec2> {
    if let Kind::Text { text, style, .. } = &o.kind {
        let l = text_layout_fx(if text.is_empty() { " " } else { text }, &style.font, style.bold, style.size, &style.fx);
        let (w, h, _, _) = text_box(l.width, l.height, style);
        Some(Vec2::new(w, h))
    } else { None }
}
/// The box a text takes, with its fill or frame: (width, height, text x offset, text y offset)
pub fn text_box(tw: f32, th: f32, style: &TextStyle) -> (f32, f32, f32, f32) {
    let s = style.size;
    match style.frame {
        None => { let p = if style.bg.is_some() { s * 0.3 } else { 0.0 }; (tw + p * 2.0, th + p * 2.0, p, p) }
        Some(ShapeKind::Ellipse) => { let (w, h) = (tw * 1.42 + s * 0.6, th * 1.42 + s * 0.5); (w, h, (w - tw) / 2.0, (h - th) / 2.0) }
        // with the tail on top, the body and the text sit lower
        Some(ShapeKind::Bubble) => { let p = s * 0.45; let (w, bh) = (tw + p * 2.0, th + p * 2.0); let h = bh / 0.75; (w, h, p, p + if style.fx.tail >= 2 { h - bh } else { 0.0 }) }
        Some(ShapeKind::RoundBubble) => { let (w, bh) = (tw * 1.42 + s * 0.6, th * 1.42 + s * 0.5); let h = bh / 0.8; (w, h, (w - tw) / 2.0, (bh - th) / 2.0 + if style.fx.tail >= 2 { h - bh } else { 0.0 }) }
        Some(ShapeKind::Cloud) => { let (w, h) = (tw * 1.55 + s * 1.2, th * 1.9 + s * 1.2); (w, h, (w - tw) / 2.0, h * 0.55 - th / 2.0) }
        Some(ShapeKind::Hexagon) | Some(ShapeKind::Parallelogram) => { let p = s * 0.45; let w = tw + p * 2.0 + th * 0.9; (w, th + p * 2.0, (w - tw) / 2.0, p) }
        Some(_) => { let p = s * 0.45; (tw + p * 2.0, th + p * 2.0, p, p) }
    }
}

// ------------------------------------------------------------------ geometry builders
fn rect_path(r: Rect) -> Option<Path> { tiny_skia::Rect::from_ltrb(r.min.x, r.min.y, r.max.x.max(r.min.x + 0.5), r.max.y.max(r.min.y + 0.5)).map(PathBuilder::from_rect) }
fn round_rect(pb: &mut PathBuilder, r: Rect, rad: f32) {
    let rad = rad.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let k = 0.5523 * rad;
    let (l, t, rr, b) = (r.min.x, r.min.y, r.max.x, r.max.y);
    pb.move_to(l + rad, t);
    pb.line_to(rr - rad, t); pb.cubic_to(rr - rad + k, t, rr, t + rad - k, rr, t + rad);
    pb.line_to(rr, b - rad); pb.cubic_to(rr, b - rad + k, rr - rad + k, b, rr - rad, b);
    pb.line_to(l + rad, b); pb.cubic_to(l + rad - k, b, l, b - rad + k, l, b - rad);
    pb.line_to(l, t + rad); pb.cubic_to(l, t + rad - k, l + rad - k, t, l + rad, t);
    pb.close();
}
fn ellipse(pb: &mut PathBuilder, c: Pos2, rx: f32, ry: f32) {
    if let Some(r) = tiny_skia::Rect::from_xywh(c.x - rx, c.y - ry, (rx * 2.0).max(0.5), (ry * 2.0).max(0.5)) { pb.push_oval(r); }
}
fn polygon(pb: &mut PathBuilder, pts: &[(f32, f32)], r: Rect) {
    for (i, (x, y)) in pts.iter().enumerate() {
        let p = (r.min.x + x * r.width(), r.min.y + y * r.height());
        if i == 0 { pb.move_to(p.0, p.1) } else { pb.line_to(p.0, p.1) }
    }
    pb.close();
}
fn star_pts(n: usize, inner: f32, rot: f32) -> Vec<(f32, f32)> {
    (0..n * 2).map(|i| { let a = rot + i as f32 * std::f32::consts::PI / n as f32; let r = if i % 2 == 0 { 0.5 } else { 0.5 * inner }; (0.5 + a.cos() * r, 0.5 + a.sin() * r) }).collect()
}
fn reg_pts(n: usize, rot: f32) -> Vec<(f32, f32)> {
    (0..n).map(|i| { let a = rot + i as f32 * 2.0 * std::f32::consts::PI / n as f32; (0.5 + a.cos() * 0.5, 0.5 + a.sin() * 0.5) }).collect()
}
const PI: f32 = std::f32::consts::PI;

/// Path of a shape that fills the rectangle `r` (returns (fill path, extra stroke-only path))
pub fn shape_path(kind: ShapeKind, r: Rect, stroke_w: f32) -> (Option<Path>, Option<Path>) {
    let mut pb = PathBuilder::new();
    let mut extra: Option<Path> = None;
    let (w, h) = (r.width(), r.height());
    match kind {
        ShapeKind::Rect => return (rect_path(r), None),
        ShapeKind::RoundRect => round_rect(&mut pb, r, w.min(h) * 0.18),
        ShapeKind::Ellipse => ellipse(&mut pb, r.center(), w / 2.0, h / 2.0),
        ShapeKind::Triangle => polygon(&mut pb, &[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)], r),
        ShapeKind::RightTriangle => polygon(&mut pb, &[(0.0, 0.0), (1.0, 1.0), (0.0, 1.0)], r),
        ShapeKind::Diamond => polygon(&mut pb, &[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)], r),
        ShapeKind::Pentagon => polygon(&mut pb, &reg_pts(5, -PI / 2.0), r),
        ShapeKind::Hexagon => polygon(&mut pb, &reg_pts(6, 0.0), r),
        ShapeKind::Octagon => polygon(&mut pb, &reg_pts(8, PI / 8.0), r),
        ShapeKind::Star => polygon(&mut pb, &star_pts(5, 0.45, -PI / 2.0), r),
        ShapeKind::Star4 => polygon(&mut pb, &star_pts(4, 0.35, -PI / 2.0), r),
        ShapeKind::Burst => polygon(&mut pb, &star_pts(12, 0.72, -PI / 2.0), r),
        ShapeKind::Heart => {
            let p = |x: f32, y: f32| (r.min.x + x * w, r.min.y + y * h);
            let (a, b) = p(0.5, 0.25); pb.move_to(a, b);
            let c = [p(0.5, 0.05), p(0.0, 0.0), p(0.0, 0.32)]; pb.cubic_to(c[0].0, c[0].1, c[1].0, c[1].1, c[2].0, c[2].1);
            let c = [p(0.0, 0.6), p(0.35, 0.78), p(0.5, 1.0)]; pb.cubic_to(c[0].0, c[0].1, c[1].0, c[1].1, c[2].0, c[2].1);
            let c = [p(0.65, 0.78), p(1.0, 0.6), p(1.0, 0.32)]; pb.cubic_to(c[0].0, c[0].1, c[1].0, c[1].1, c[2].0, c[2].1);
            let c = [p(1.0, 0.0), p(0.5, 0.05), p(0.5, 0.25)]; pb.cubic_to(c[0].0, c[0].1, c[1].0, c[1].1, c[2].0, c[2].1);
            pb.close();
        }
        ShapeKind::Bubble => {
            let body = Rect::from_min_max(r.min, pos2(r.max.x, r.min.y + h * 0.75));
            let rad = body.width().min(body.height()) * 0.18;
            let (l, t, rr, b) = (body.min.x, body.min.y, body.max.x, body.max.y);
            let k = 0.5523 * rad;
            pb.move_to(l + rad, t); pb.line_to(rr - rad, t); pb.cubic_to(rr - rad + k, t, rr, t + rad - k, rr, t + rad);
            pb.line_to(rr, b - rad); pb.cubic_to(rr, b - rad + k, rr - rad + k, b, rr - rad, b);
            pb.line_to(l + w * 0.42, b); pb.line_to(l + w * 0.2, r.max.y); pb.line_to(l + w * 0.26, b);
            pb.line_to(l + rad, b); pb.cubic_to(l + rad - k, b, l, b - rad + k, l, b - rad);
            pb.line_to(l, t + rad); pb.cubic_to(l, t + rad - k, l + rad - k, t, l + rad, t); pb.close();
        }
        ShapeKind::RoundBubble => {
            // ellipse body with a small tail
            let c = pos2(r.center().x, r.min.y + h * 0.4); let (rx, ry) = (w / 2.0, h * 0.4);
            let n = 48; let a0 = 1.85f32; let a1 = 2.25f32;
            for i in 0..=n {
                let a = a1 + (2.0 * PI - (a1 - a0)) * i as f32 / n as f32;
                let p = (c.x + a.cos() * rx, c.y + a.sin() * ry);
                if i == 0 { pb.move_to(p.0, p.1) } else { pb.line_to(p.0, p.1) }
            }
            pb.line_to(r.min.x + w * 0.18, r.max.y); pb.close();
        }
        ShapeKind::Cloud => {
            for (cx, cy, rr) in [(0.3, 0.55, 0.26), (0.5, 0.4, 0.3), (0.72, 0.55, 0.26), (0.5, 0.68, 0.26), (0.18, 0.68, 0.17), (0.84, 0.68, 0.16)] {
                ellipse(&mut pb, pos2(r.min.x + cx * w, r.min.y + cy * h), rr * w * 0.95, rr * h * 1.1);
            }
            // drawn as union: fill only (outline handled by caller with even-odd off)
        }
        ShapeKind::Cross => polygon(&mut pb, &[(0.35, 0.0), (0.65, 0.0), (0.65, 0.35), (1.0, 0.35), (1.0, 0.65), (0.65, 0.65), (0.65, 1.0), (0.35, 1.0), (0.35, 0.65), (0.0, 0.65), (0.0, 0.35), (0.35, 0.35)], r),
        ShapeKind::Check => polygon(&mut pb, &[(0.0, 0.55), (0.15, 0.4), (0.38, 0.62), (0.85, 0.08), (1.0, 0.22), (0.38, 0.92)], r),
        ShapeKind::Parallelogram => polygon(&mut pb, &[(0.22, 0.0), (1.0, 0.0), (0.78, 1.0), (0.0, 1.0)], r),
        ShapeKind::Trapezoid => polygon(&mut pb, &[(0.22, 0.0), (0.78, 0.0), (1.0, 1.0), (0.0, 1.0)], r),
        ShapeKind::BlockArrowRight => polygon(&mut pb, &[(0.0, 0.28), (0.6, 0.28), (0.6, 0.0), (1.0, 0.5), (0.6, 1.0), (0.6, 0.72), (0.0, 0.72)], r),
        ShapeKind::BlockArrowLeft => polygon(&mut pb, &[(1.0, 0.28), (0.4, 0.28), (0.4, 0.0), (0.0, 0.5), (0.4, 1.0), (0.4, 0.72), (1.0, 0.72)], r),
        ShapeKind::BlockArrowUp => polygon(&mut pb, &[(0.28, 1.0), (0.28, 0.4), (0.0, 0.4), (0.5, 0.0), (1.0, 0.4), (0.72, 0.4), (0.72, 1.0)], r),
        ShapeKind::BlockArrowDown => polygon(&mut pb, &[(0.28, 0.0), (0.28, 0.6), (0.0, 0.6), (0.5, 1.0), (1.0, 0.6), (0.72, 0.6), (0.72, 0.0)], r),
        ShapeKind::DoubleBlockArrow => polygon(&mut pb, &[(0.0, 0.5), (0.25, 0.0), (0.25, 0.28), (0.75, 0.28), (0.75, 0.0), (1.0, 0.5), (0.75, 1.0), (0.75, 0.72), (0.25, 0.72), (0.25, 1.0)], r),
        ShapeKind::Chevron => polygon(&mut pb, &[(0.0, 0.0), (0.7, 0.0), (1.0, 0.5), (0.7, 1.0), (0.0, 1.0), (0.3, 0.5)], r),
        ShapeKind::NoSign => {
            ellipse(&mut pb, r.center(), w / 2.0, h / 2.0);
            let mut eb = PathBuilder::new();
            let a = PI / 4.0; let (rx, ry) = (w / 2.0 - stroke_w / 2.0, h / 2.0 - stroke_w / 2.0);
            let c = r.center();
            eb.move_to(c.x - a.cos() * rx, c.y - a.sin() * ry); eb.line_to(c.x + a.cos() * rx, c.y + a.sin() * ry);
            extra = eb.finish();
        }
        ShapeKind::Frame => {
            round_rect(&mut pb, r, 0.0);
            let i = w.min(h) * 0.12;
            let inner = Rect::from_min_max(pos2(r.min.x + i, r.min.y + i), pos2(r.max.x - i, r.max.y - i));
            let mut eb = PathBuilder::new(); round_rect(&mut eb, inner, 0.0); extra = eb.finish();
        }
        ShapeKind::Cylinder => {
            let ry = h * 0.12; let rx = w / 2.0; let c = r.center().x;
            pb.move_to(r.min.x, r.min.y + ry); pb.line_to(r.min.x, r.max.y - ry);
            pb.cubic_to(r.min.x, r.max.y + ry * 0.33, r.max.x, r.max.y + ry * 0.33, r.max.x, r.max.y - ry);
            pb.line_to(r.max.x, r.min.y + ry);
            pb.cubic_to(r.max.x, r.min.y - ry * 0.33, r.min.x, r.min.y - ry * 0.33, r.min.x, r.min.y + ry);
            pb.close();
            let mut eb = PathBuilder::new(); ellipse(&mut eb, pos2(c, r.min.y + ry), rx, ry); extra = eb.finish();
        }
        ShapeKind::Bracket => {
            // open bracket: drawn as stroke only
            let mut eb = PathBuilder::new();
            eb.move_to(r.min.x + w * 0.6, r.min.y); eb.line_to(r.min.x, r.min.y); eb.line_to(r.min.x, r.max.y); eb.line_to(r.min.x + w * 0.6, r.max.y);
            return (None, eb.finish());
        }
    }
    (pb.finish(), extra)
}

// ------------------------------------------------------------------ stamps
pub fn stamp_path(shape: StampShape, c: Pos2, s: f32) -> Option<Path> {
    let r = s / 2.0;
    let mut pb = PathBuilder::new();
    let rect = |k: f32| Rect::from_center_size(c, Vec2::splat(s * k));
    match shape {
        StampShape::Circle => ellipse(&mut pb, c, r, r),
        StampShape::Rounded => round_rect(&mut pb, rect(1.0), s * 0.26),
        StampShape::Square => round_rect(&mut pb, rect(1.0), s * 0.04),
        StampShape::Diamond => polygon(&mut pb, &[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)], rect(1.25)),
        StampShape::Hexagon => polygon(&mut pb, &reg_pts(6, 0.0), rect(1.1)),
        StampShape::Octagon => polygon(&mut pb, &reg_pts(8, PI / 8.0), rect(1.06)),
        StampShape::Star => polygon(&mut pb, &star_pts(5, 0.55, -PI / 2.0), rect(1.45)),
        StampShape::Triangle => polygon(&mut pb, &reg_pts(3, -PI / 2.0), Rect::from_center_size(pos2(c.x, c.y - s * 0.1), Vec2::splat(s * 1.45))),
        StampShape::Pin => {
            pb.move_to(c.x, c.y + r * 1.9);
            pb.cubic_to(c.x - r * 0.35, c.y + r * 1.2, c.x - r, c.y + r * 0.75, c.x - r, c.y);
            pb.cubic_to(c.x - r, c.y - r * 1.33, c.x + r, c.y - r * 1.33, c.x + r, c.y);
            pb.cubic_to(c.x + r, c.y + r * 0.75, c.x + r * 0.35, c.y + r * 1.2, c.x, c.y + r * 1.9);
            pb.close();
        }
        StampShape::Bubble => {
            let b = Rect::from_center_size(c, Vec2::new(s * 1.1, s * 0.95));
            round_rect(&mut pb, b, s * 0.2);
            pb.move_to(c.x - s * 0.25, b.max.y - 1.0); pb.line_to(c.x - s * 0.42, b.max.y + s * 0.35); pb.line_to(c.x + s * 0.05, b.max.y - 1.0); pb.close();
        }
        StampShape::Shield => {
            pb.move_to(c.x, c.y - r * 1.05); pb.line_to(c.x + r * 0.95, c.y - r * 0.65); pb.line_to(c.x + r * 0.85, c.y + r * 0.25);
            pb.quad_to(c.x + r * 0.6, c.y + r * 0.9, c.x, c.y + r * 1.15); pb.quad_to(c.x - r * 0.6, c.y + r * 0.9, c.x - r * 0.85, c.y + r * 0.25);
            pb.line_to(c.x - r * 0.95, c.y - r * 0.65); pb.close();
        }
        StampShape::Tag => polygon(&mut pb, &[(0.0, 0.0), (0.72, 0.0), (1.0, 0.5), (0.72, 1.0), (0.0, 1.0)], Rect::from_center_size(c, Vec2::new(s * 1.35, s * 0.9))),
    }
    pb.finish()
}

// ------------------------------------------------------------------ effects
fn box_blur(pm: &mut Pixmap, r: Rect, radius: f32) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let x0 = (r.min.x.floor() as i32).clamp(0, w); let x1 = (r.max.x.ceil() as i32).clamp(0, w);
    let y0 = (r.min.y.floor() as i32).clamp(0, h); let y1 = (r.max.y.ceil() as i32).clamp(0, h);
    if x1 - x0 < 2 || y1 - y0 < 2 { return; }
    let rad = (radius.max(1.0) as i32).max(1);
    let rw = (x1 - x0) as usize; let rh = (y1 - y0) as usize;
    let data = pm.data_mut();
    let mut buf: Vec<[f32; 4]> = vec![[0.0; 4]; rw * rh];
    for y in 0..rh { for x in 0..rw { let i = (((y0 as usize + y) * w as usize) + x0 as usize + x) * 4; buf[y * rw + x] = [data[i] as f32, data[i + 1] as f32, data[i + 2] as f32, data[i + 3] as f32]; } }
    let mut tmp = buf.clone();
    for _ in 0..3 {
        // horizontal
        for y in 0..rh {
            let row = &buf[y * rw..(y + 1) * rw];
            let mut acc = [0.0f32; 4]; let mut cnt = 0.0;
            for x in 0..=(rad as usize).min(rw - 1) { for c in 0..4 { acc[c] += row[x][c]; } cnt += 1.0; }
            for x in 0..rw {
                for c in 0..4 { tmp[y * rw + x][c] = acc[c] / cnt; }
                let add = x + rad as usize + 1; if add < rw { for c in 0..4 { acc[c] += row[add][c]; } cnt += 1.0; }
                if x >= rad as usize { let sub = x - rad as usize; for c in 0..4 { acc[c] -= row[sub][c]; } cnt -= 1.0; }
            }
        }
        // vertical
        for x in 0..rw {
            let mut acc = [0.0f32; 4]; let mut cnt = 0.0;
            for y in 0..=(rad as usize).min(rh - 1) { for c in 0..4 { acc[c] += tmp[y * rw + x][c]; } cnt += 1.0; }
            for y in 0..rh {
                for c in 0..4 { buf[y * rw + x][c] = acc[c] / cnt; }
                let add = y + rad as usize + 1; if add < rh { for c in 0..4 { acc[c] += tmp[add * rw + x][c]; } cnt += 1.0; }
                if y >= rad as usize { let sub = y - rad as usize; for c in 0..4 { acc[c] -= tmp[sub * rw + x][c]; } cnt -= 1.0; }
            }
        }
    }
    for y in 0..rh { for x in 0..rw { let i = (((y0 as usize + y) * w as usize) + x0 as usize + x) * 4; let v = buf[y * rw + x]; for c in 0..4 { data[i + c] = v[c].round().clamp(0.0, 255.0) as u8; } } }
}
fn pixelate(pm: &mut Pixmap, r: Rect, block: f32) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let x0 = (r.min.x.floor() as i32).clamp(0, w); let x1 = (r.max.x.ceil() as i32).clamp(0, w);
    let y0 = (r.min.y.floor() as i32).clamp(0, h); let y1 = (r.max.y.ceil() as i32).clamp(0, h);
    let b = (block.max(2.0)) as i32;
    let data = pm.data_mut();
    let mut by = y0;
    while by < y1 {
        let mut bx = x0;
        while bx < x1 {
            let ex = (bx + b).min(x1); let ey = (by + b).min(y1);
            let mut acc = [0u32; 4]; let mut n = 0u32;
            for y in by..ey { for x in bx..ex { let i = ((y * w + x) * 4) as usize; for c in 0..4 { acc[c] += data[i + c] as u32; } n += 1; } }
            if n > 0 { for y in by..ey { for x in bx..ex { let i = ((y * w + x) * 4) as usize; for c in 0..4 { data[i + c] = (acc[c] / n) as u8; } } } }
            bx += b;
        }
        by += b;
    }
}

// ------------------------------------------------------------------ arrows
fn head_shape(pb_fill: &mut PathBuilder, pb_stroke: &mut PathBuilder, head: Head, tip: Pos2, dir: Vec2, w: f32, len: f32) {
    let d = dir.normalized(); let n = Vec2::new(-d.y, d.x);
    let hl = len; let hw = len * 0.62;
    match head {
        Head::None => {}
        Head::Filled => {
            let b = tip - d * hl; let m = tip - d * hl * 0.78;
            pb_fill.move_to(tip.x, tip.y); pb_fill.line_to((b + n * hw).x, (b + n * hw).y); pb_fill.line_to(m.x, m.y); pb_fill.line_to((b - n * hw).x, (b - n * hw).y); pb_fill.close();
        }
        Head::Open => {
            let b = tip - d * hl;
            pb_stroke.move_to((b + n * hw).x, (b + n * hw).y); pb_stroke.line_to(tip.x, tip.y); pb_stroke.line_to((b - n * hw).x, (b - n * hw).y);
        }
        Head::Hollow => {
            let b = tip - d * hl;
            pb_stroke.move_to(tip.x, tip.y); pb_stroke.line_to((b + n * hw).x, (b + n * hw).y); pb_stroke.line_to((b - n * hw).x, (b - n * hw).y); pb_stroke.close();
        }
        Head::Dot => { let c = tip - d * (w * 1.4); ellipse(pb_fill, c, w * 1.6, w * 1.6); }
        Head::Diamond => {
            let m = tip - d * hl * 0.5; let b = tip - d * hl;
            pb_fill.move_to(tip.x, tip.y); pb_fill.line_to((m + n * hw * 0.6).x, (m + n * hw * 0.6).y); pb_fill.line_to(b.x, b.y); pb_fill.line_to((m - n * hw * 0.6).x, (m - n * hw * 0.6).y); pb_fill.close();
        }
        Head::Bar => { pb_stroke.move_to((tip + n * hw).x, (tip + n * hw).y); pb_stroke.line_to((tip - n * hw).x, (tip - n * hw).y); }
    }
}
fn inset(head: Head, len: f32, w: f32) -> f32 {
    match head { Head::Filled => len * 0.7, Head::Hollow => len * 0.95, Head::Diamond => len * 0.9, Head::Dot => w * 2.5, _ => 0.0 }
}
fn draw_arrow(pm: &mut Pixmap, a: Pos2, b: Pos2, ctrl: Pos2, st: ArrowStyle, col: Rgba, w: f32, dashed: bool, op: f32, tf: Transform) {
    let len_total = (b - a).length();
    if len_total < 1.0 { return; }
    let hl = (w * 3.6).max(12.0).min(len_total * 0.6);
    let curved = st.body == Body::Curved;
    let dir_end = if curved { b - ctrl } else { b - a };
    let dir_start = if curved { a - ctrl } else { a - b };
    let dir_end = if dir_end.length() < 0.1 { b - a } else { dir_end };
    let dir_start = if dir_start.length() < 0.1 { a - b } else { dir_start };
    let mut fill = PathBuilder::new(); let mut strk = PathBuilder::new();
    let p = paint(col, op);
    let mut stroke = Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    if st.body == Body::Tapered {
        let d = (b - a).normalized(); let n = Vec2::new(-d.y, d.x);
        let w0 = (w * 0.25).max(1.0); let w1 = w * 1.15;
        let hl2 = hl * 1.15; let base = b - d * hl2 * 0.72;
        let mut pb = PathBuilder::new();
        let q = |v: Pos2| (v.x, v.y);
        let (x, y) = q(a + n * w0 / 2.0); pb.move_to(x, y);
        let (x, y) = q(base + n * w1 / 2.0); pb.line_to(x, y);
        let (x, y) = q(base - n * w1 / 2.0); pb.line_to(x, y);
        let (x, y) = q(a - n * w0 / 2.0); pb.line_to(x, y); pb.close();
        ellipse(&mut pb, a, w0 / 2.0, w0 / 2.0);
        let hb = b - d * hl2; let m = b - d * hl2 * 0.7; let hw = hl2 * 0.62;
        let (x, y) = q(b); pb.move_to(x, y);
        let (x, y) = q(hb + n * hw); pb.line_to(x, y);
        let (x, y) = q(m); pb.line_to(x, y);
        let (x, y) = q(hb - n * hw); pb.line_to(x, y); pb.close();
        if let Some(path) = pb.finish() { pm.fill_path(&path, &p, FillRule::Winding, tf, None); }
        return;
    }
    // shaft, shortened under solid heads
    let ia = inset(st.start, hl, w); let ib = inset(st.end, hl, w);
    let sa2 = if curved { a } else { a + (b - a).normalized() * ia };
    let sb2 = if curved { b } else { b - (b - a).normalized() * ib };
    let mut shaft = PathBuilder::new();
    shaft.move_to(sa2.x, sa2.y);
    if curved { shaft.quad_to(ctrl.x, ctrl.y, sb2.x, sb2.y) } else { shaft.line_to(sb2.x, sb2.y) }
    if dashed { stroke.dash = StrokeDash::new(vec![w * 2.5, w * 2.0], 0.0); }
    if let Some(path) = shaft.finish() { pm.stroke_path(&path, &p, &stroke, tf, None); }
    stroke.dash = None;
    head_shape(&mut fill, &mut strk, st.end, b, dir_end, w, hl);
    head_shape(&mut fill, &mut strk, st.start, a, dir_start, w, hl);
    if let Some(path) = fill.finish() { pm.fill_path(&path, &p, FillRule::Winding, tf, None); }
    if let Some(path) = strk.finish() { pm.stroke_path(&path, &p, &stroke, tf, None); }
}

// ------------------------------------------------------------------ main compose
pub struct RenderOpts<'a> { pub hide: Option<u64>, pub base_override: Option<&'a Pixmap> }

pub fn draw_object(pm: &mut Pixmap, o: &Obj, doc_w: f32, doc_h: f32, spot_done: &mut bool, all: &[Obj]) {
    let op = o.opacity.clamp(0.05, 1.0);
    // rotated objects: drawn upright on a small layer, then turned around their centre
    if o.rot.abs() > 0.01 && o.can_rotate() {
        let bb0 = o.bbox(text_size(o));
        let c = bb0.center();
        let bb = bb0.expand(o.width * 2.0 + 16.0);
        let (lx, ly) = (bb.min.x.floor(), bb.min.y.floor());
        let (lw, lh) = ((bb.width().ceil() + 2.0) as u32, (bb.height().ceil() + 2.0) as u32);
        let Some(mut layer) = Pixmap::new(lw.clamp(1, 20000), lh.clamp(1, 20000)) else { return };
        let mut o2 = o.clone(); o2.rot = 0.0; o2.opacity = 1.0; o2.translate(Vec2::new(-lx, -ly));
        draw_object(&mut layer, &o2, doc_w, doc_h, spot_done, all);
        let mut pp = PixmapPaint::default(); pp.opacity = op; pp.quality = FilterQuality::Bicubic;
        let t = Transform::from_translate(lx, ly).post_rotate_at(o.rot, c.x, c.y);
        pm.draw_pixmap(0, 0, layer.as_ref(), &pp, t, None);
        return;
    }
    // objects with transparency are drawn on a layer so overlapping parts don't double up
    if op < 0.999 && !matches!(o.kind, Kind::Blur { .. } | Kind::Spotlight { .. } | Kind::Pen { highlighter: true, .. }) {
        let mut layer = Pixmap::new(pm.width(), pm.height()).unwrap();
        let mut o2 = o.clone(); o2.opacity = 1.0;
        draw_object(&mut layer, &o2, doc_w, doc_h, spot_done, all);
        let mut pp = PixmapPaint::default(); pp.opacity = op;
        pm.draw_pixmap(0, 0, layer.as_ref(), &pp, Transform::identity(), None);
        return;
    }
    let tf = Transform::identity();
    let shadow = |pm: &mut Pixmap, f: &dyn Fn(&mut Pixmap, Rgba, Transform)| {
        if o.shadow {
            let off = (o.width * 0.35).clamp(1.5, 5.0);
            f(pm, Rgba([0, 0, 0, 60]), Transform::from_translate(off * 0.6, off));
            f(pm, Rgba([0, 0, 0, 35]), Transform::from_translate(off * 0.9, off * 1.6));
        }
    };
    match &o.kind {
        Kind::Arrow { a, b, ctrl, style } => {
            shadow(pm, &|pm, c, t| draw_arrow(pm, *a, *b, *ctrl, *style, c, o.width, o.dashed, 1.0, t));
            draw_arrow(pm, *a, *b, *ctrl, *style, o.color, o.width, o.dashed, op, tf);
        }
        Kind::Shape { rect, shape, fill } => {
            let r = Rect::from_min_max(rect.min.min(rect.max), rect.max.max(rect.min));
            let (path, extra) = shape_path(*shape, r, o.width);
            let mut stroke = Stroke { width: o.width, line_join: LineJoin::Round, line_cap: LineCap::Round, ..Default::default() };
            if o.dashed { stroke.dash = StrokeDash::new(vec![o.width * 2.5, o.width * 2.0], 0.0); }
            let rule = FillRule::Winding;
            let draw = |pm: &mut Pixmap, c: Option<Rgba>, t: Transform| {
                let shadow_only = c.is_some();
                if let Some(p) = &path {
                    if let Some(f) = fill { pm.fill_path(p, &paint(c.unwrap_or(*f), 1.0), rule, t, None); }
                    if o.width > 0.0 {
                        if *shape == ShapeKind::Cloud {
                            // outline of the union of circles: thick stroke on a layer, inside cleared
                            let mut layer = Pixmap::new(pm.width(), pm.height()).unwrap();
                            let mut s2 = stroke.clone(); s2.width = o.width * 2.0;
                            layer.stroke_path(p, &paint(c.unwrap_or(o.color), 1.0), &s2, t, None);
                            let mut clear = Paint::default(); clear.blend_mode = BlendMode::Clear; clear.anti_alias = true;
                            layer.fill_path(p, &clear, rule, t, None);
                            pm.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
                        } else {
                            pm.stroke_path(p, &paint(c.unwrap_or(o.color), 1.0), &stroke, t, None);
                        }
                    }
                }
                if let Some(e) = &extra { pm.stroke_path(e, &paint(c.unwrap_or(o.color), 1.0), &stroke, t, None); }
                let _ = shadow_only;
            };
            shadow(pm, &|pm, c, t| draw(pm, Some(c), t));
            draw(pm, None, tf);
        }
        Kind::Pen { pts, highlighter } => {
            if pts.is_empty() { return; }
            let mut pb = PathBuilder::new();
            pb.move_to(pts[0].x, pts[0].y);
            if pts.len() == 1 { pb.line_to(pts[0].x + 0.1, pts[0].y); }
            for i in 1..pts.len() {
                // smooth with midpoints
                if i + 1 < pts.len() { let m = pos2((pts[i].x + pts[i + 1].x) / 2.0, (pts[i].y + pts[i + 1].y) / 2.0); pb.quad_to(pts[i].x, pts[i].y, m.x, m.y); }
                else { pb.line_to(pts[i].x, pts[i].y); }
            }
            if let Some(path) = pb.finish() {
                let stroke = Stroke { width: o.width, line_cap: if *highlighter { LineCap::Square } else { LineCap::Round }, line_join: LineJoin::Round, ..Default::default() };
                if *highlighter {
                    let mut p = paint(o.color.with_alpha(0.55), 1.0); p.blend_mode = BlendMode::Multiply;
                    pm.stroke_path(&path, &p, &stroke, tf, None);
                } else {
                    let s2 = stroke.clone();
                    shadow(pm, &|pm, c, t| pm.stroke_path(&path, &paint(c, 1.0), &s2, t, None));
                    pm.stroke_path(&path, &paint(o.color, op), &stroke, tf, None);
                }
            }
        }
        Kind::Text { pos, text, style } => {
            if text.is_empty() { return; }
            let l = text_layout_fx(text, &style.font, style.bold, style.size, &style.fx);
            let (bw, bh, ox, oy) = text_box(l.width, l.height, style);
            let left = if o.rtl_text() { pos.x - bw } else { pos.x };
            let boxr = Rect::from_min_size(pos2(left, pos.y), Vec2::new(bw, bh));
            match style.frame {
                None => if let Some(bg) = style.bg {
                    let mut pb = PathBuilder::new(); round_rect(&mut pb, boxr, style.size * 0.22);
                    if let Some(p) = pb.finish() { pm.fill_path(&p, &paint(bg, 1.0), FillRule::Winding, tf, None); }
                },
                Some(kind) => {
                    let fw = style.frame_w.max(0.0);
                    let inner = boxr.shrink(fw / 2.0 + 0.5);
                    if let (Some(p), _) = shape_path(kind, inner, fw) {
                        // the bubble's tail on another side: mirror the shape around its middle
                        let tail = if matches!(kind, ShapeKind::Bubble | ShapeKind::RoundBubble) { style.fx.tail } else { 0 };
                        let (sx, sy) = (if tail % 2 == 1 { -1.0 } else { 1.0 }, if tail >= 2 { -1.0 } else { 1.0 });
                        let c = inner.center();
                        let p = if tail == 0 { p } else { match p.transform(Transform::from_row(sx, 0.0, 0.0, sy, c.x * (1.0 - sx), c.y * (1.0 - sy))) { Some(q) => q, None => return } };
                        let stroke = Stroke { width: fw, line_join: LineJoin::Round, line_cap: LineCap::Round, ..Default::default() };
                        if o.shadow { pm.fill_path(&p, &paint(Rgba([0, 0, 0, 60]), 1.0), FillRule::Winding, Transform::from_translate(fw + 2.0, fw + 3.0), None); }
                        if kind == ShapeKind::Cloud {
                            // the outline of joined circles: a thick stroke, then the fill over the inside lines
                            // fill first, then only the outer edge of the circles, so a see-through fill shows no inner lines
                            if let Some(bg) = style.bg { pm.fill_path(&p, &paint(bg, 1.0), FillRule::Winding, tf, None); }
                            if fw > 0.0 {
                                if let Some(mut layer) = Pixmap::new(pm.width(), pm.height()) {
                                    let mut s2 = stroke.clone(); s2.width = fw * 2.0;
                                    layer.stroke_path(&p, &paint(style.frame_color, 1.0), &s2, tf, None);
                                    let mut clear = Paint::default(); clear.blend_mode = BlendMode::Clear; clear.anti_alias = true;
                                    layer.fill_path(&p, &clear, FillRule::Winding, tf, None);
                                    pm.draw_pixmap(0, 0, layer.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
                                }
                            }
                        } else {
                            if let Some(bg) = style.bg { pm.fill_path(&p, &paint(bg, 1.0), FillRule::Winding, tf, None); }
                            if fw > 0.0 { pm.stroke_path(&p, &paint(style.frame_color, 1.0), &stroke, tf, None); }
                        }
                    }
                }
            }
            if let Some(path) = text::text_path(&l, left + ox, pos.y + oy) {
                // glow or soft coloured shadow, drawn blurred on a small layer under the letters
                let fx = style.fx;
                if fx.effect > 0 {
                    let rad = (style.size * fx.effect_size).max(1.0);
                    let b = path.bounds();
                    let pad = rad * 3.0 + 4.0;
                    let (off_x, off_y) = if fx.effect == 2 { (style.size * 0.07 + 1.0, style.size * 0.09 + 1.0) } else { (0.0, 0.0) };
                    let (lx, ly) = ((b.left() - pad + off_x).floor(), (b.top() - pad + off_y).floor());
                    let (lw, lh) = ((b.width() + pad * 2.0).ceil() as u32, (b.height() + pad * 2.0).ceil() as u32);
                    if lw < 6000 && lh < 6000 {
                        if let Some(mut layer) = Pixmap::new(lw.max(1), lh.max(1)) {
                            let t = Transform::from_translate(-lx + off_x, -ly + off_y);
                            let c = paint(fx.effect_color, 1.0);
                            layer.fill_path(&path, &c, FillRule::Winding, t, None);
                            if fx.effect == 1 { layer.stroke_path(&path, &c, &Stroke { width: rad, line_join: LineJoin::Round, ..Default::default() }, t, None); }
                            let blur = if fx.effect == 1 { rad * 0.6 } else { rad * 0.35 };
                            box_blur(&mut layer, Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(lw as f32, lh as f32)), blur);
                            // a glow is drawn twice so it stays bright near the letters
                            for _ in 0..(if fx.effect == 1 { 2 } else { 1 }) { pm.draw_pixmap(lx as i32, ly as i32, layer.as_ref(), &PixmapPaint::default(), tf, None); }
                        }
                    }
                }
                if o.shadow && fx.effect == 0 && style.bg.is_none() && style.frame.is_none() {
                    pm.fill_path(&path, &paint(Rgba([0, 0, 0, 90]), 1.0), FillRule::Winding, Transform::from_translate(style.size * 0.04 + 1.0, style.size * 0.05 + 1.0), None);
                }
                if style.outline {
                    let oc = style.outline_color.unwrap_or_else(|| o.color.contrast());
                    let s = Stroke { width: (style.size * style.outline_w).max(1.5), line_join: LineJoin::Round, ..Default::default() };
                    pm.stroke_path(&path, &paint(oc, 1.0), &s, tf, None);
                }
                match fx.gradient {
                    Some(g2) => {
                        let (y0, y1) = (pos.y + oy, pos.y + oy + l.height.max(1.0));
                        let shader = tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, y0), tiny_skia::Point::from_xy(0.0, y1), vec![tiny_skia::GradientStop::new(0.0, color(o.color, 1.0)), tiny_skia::GradientStop::new(1.0, color(g2, 1.0))], tiny_skia::SpreadMode::Pad, Transform::identity());
                        let mut gp = Paint::default(); gp.anti_alias = true;
                        match shader { Some(sh) => { gp.shader = sh; pm.fill_path(&path, &gp, FillRule::Winding, tf, None); } None => { pm.fill_path(&path, &paint(o.color, 1.0), FillRule::Winding, tf, None); } }
                    }
                    None => pm.fill_path(&path, &paint(o.color, 1.0), FillRule::Winding, tf, None),
                }
            }
        }
        Kind::Stamp { c, num, fmt, shape, style, size } => {
            let Some(path) = stamp_path(*shape, *c, *size) else { return };
            let sw = (size * 0.075).max(2.0);
            if o.shadow || *style == StampStyle::Ring {
                pm.fill_path(&path, &paint(Rgba([0, 0, 0, 70]), 1.0), FillRule::Winding, Transform::from_translate(0.0, size * 0.06), None);
            }
            let (fill, stroke_c, text_c) = match style {
                StampStyle::Solid => (o.color, None, o.color.contrast()),
                StampStyle::Ring => (o.color, Some(Rgba::WHITE), o.color.contrast()),
                StampStyle::Outline => (Rgba::WHITE, Some(o.color), o.color),
            };
            pm.fill_path(&path, &paint(fill, 1.0), FillRule::Winding, tf, None);
            if let Some(sc) = stroke_c { pm.stroke_path(&path, &paint(sc, 1.0), &Stroke { width: sw, line_join: LineJoin::Round, ..Default::default() }, tf, None); }
            let label = format_number(*num, *fmt);
            let k = match shape { StampShape::Star | StampShape::Triangle => 0.42, StampShape::Diamond => 0.48, _ => 0.56 };
            let n = label.chars().count();
            let fs = size * k * if n > 2 { 0.62 } else if n == 2 { 0.8 } else { 1.0 };
            let l = text_layout(&label, &text::default_font(), true, fs);
            let yoff = match shape { StampShape::Bubble => -size * 0.02, StampShape::Triangle => size * 0.05, StampShape::Tag => 0.0, _ => 0.0 };
            let xoff = if *shape == StampShape::Tag { -size * 0.08 } else { 0.0 };
            if let Some(tp) = text::text_path(&l, c.x - l.width / 2.0 + xoff, c.y - l.height / 2.0 + yoff) { pm.fill_path(&tp, &paint(text_c, 1.0), FillRule::Winding, tf, None); }
        }
        Kind::Blur { rect, strength, pixelate: px } => {
            let r = Rect::from_min_max(rect.min.min(rect.max), rect.max.max(rect.min));
            if *px { pixelate(pm, r, *strength); } else { box_blur(pm, r, *strength); }
        }
        Kind::Spotlight { .. } => {
            if *spot_done { return; }
            *spot_done = true;
            let mut pb = PathBuilder::new();
            if let Some(full) = tiny_skia::Rect::from_xywh(-5.0, -5.0, doc_w + 10.0, doc_h + 10.0) { pb.push_rect(full); }
            let mut dim = 0.6;
            for s in all { if let Kind::Spotlight { rect, ellipse: el, dim: d } = &s.kind {
                dim = *d;
                let r = Rect::from_min_max(rect.min.min(rect.max), rect.max.max(rect.min));
                if *el { ellipse(&mut pb, r.center(), r.width() / 2.0, r.height() / 2.0) } else { round_rect(&mut pb, r, 6.0_f32.min(r.width() / 4.0)) }
            } }
            if let Some(p) = pb.finish() { pm.fill_path(&p, &paint(Rgba([0, 0, 0, 255]), dim), FillRule::EvenOdd, tf, None); }
        }
        Kind::Image { img, quad: Some(q), .. } => {
            if let Some((warped, ox, oy)) = crate::ops::warp_into(img, q) {
                let pmw = image_to_pixmap(&warped);
                let mut pp = PixmapPaint::default(); pp.opacity = op;
                pm.draw_pixmap(ox, oy, pmw.as_ref(), &pp, Transform::identity(), None);
            }
        }
        Kind::Image { img, rect, .. } => {
            let src = image_to_pixmap(img);
            let sx = rect.width() / img.width() as f32; let sy = rect.height() / img.height() as f32;
            let mut pp = PixmapPaint::default(); pp.quality = FilterQuality::Bicubic; pp.opacity = op;
            if o.shadow {
                if let Some(r) = tiny_skia::Rect::from_xywh(rect.min.x + 3.0, rect.min.y + 5.0, rect.width(), rect.height()) { pm.fill_rect(r, &paint(Rgba([0, 0, 0, 60]), 1.0), tf, None); }
            }
            pm.draw_pixmap(0, 0, src.as_ref(), &pp, Transform::from_row(sx, 0.0, 0.0, sy, rect.min.x, rect.min.y), None);
        }
    }
}

/// Draw base + objects
pub fn compose(base: &Pixmap, objs: &[Obj], opts: &RenderOpts) -> Pixmap {
    let mut pm = opts.base_override.unwrap_or(base).clone();
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let mut spot = false;
    let visible: Vec<Obj> = objs.iter().filter(|o| Some(o.id) != opts.hide).cloned().collect();
    for o in &visible { draw_object(&mut pm, o, w, h, &mut spot, &visible); }
    pm
}
/// Draw the objects straight onto `pm` (no copy)
pub fn draw_all(pm: &mut Pixmap, objs: &[Obj]) {
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let mut spot = false;
    for o in objs { draw_object(pm, o, w, h, &mut spot, objs); }
}

#[cfg(test)]
mod bench {
    use super::*;
    use crate::obj::*;
    use eframe::egui::{pos2, Rect};
    /// cargo test --release big_image_cost -- --ignored --nocapture
    #[test]
    #[ignore]
    fn big_image_cost() {
        for (w, h) in [(3840u32, 2160u32), (8000, 6000), (1920, 30000)] {
            let base = tiny_skia::Pixmap::new(w, h).unwrap();
            let objs: Vec<Obj> = (0..10).map(|i| Obj { id: i, kind: Kind::Shape { rect: Rect::from_min_size(pos2(100.0 + i as f32 * 150.0, 300.0), eframe::egui::vec2(120.0, 100.0)), shape: ShapeKind::Rect, fill: None }, color: Rgba::RED, width: 6.0, dashed: false, shadow: true, opacity: 1.0, rot: 0.0 }).collect();
            let t = std::time::Instant::now();
            let pm = compose(&base, &objs, &RenderOpts { hide: None, base_override: None });
            let c = t.elapsed().as_secs_f64() * 1000.0;
            let t = std::time::Instant::now();
            let v = pm.data().to_vec(); let mut tiles = 0usize;
            let tile = 4096u32; let mut ty = 0; while ty < h { let th = tile.min(h - ty); let mut tx = 0; while tx < w { let tw = tile.min(w - tx); let mut buf = Vec::with_capacity((tw * th * 4) as usize); for y in ty..ty + th { let s0 = ((y * w + tx) * 4) as usize; buf.extend_from_slice(&v[s0..s0 + (tw * 4) as usize]); } tiles += buf.len(); tx += tw; } ty += th; }
            let cp = t.elapsed().as_secs_f64() * 1000.0;
            eprintln!("{}x{} ({} MB): compose {:.0} ms, copies for upload {:.0} ms ({})", w, h, w as u64 * h as u64 * 4 / 1_000_000, c, cp, tiles);
        }
    }
    /// cargo test --release drag_cost -- --ignored --nocapture
    #[test]
    #[ignore]
    fn drag_cost() {
        let base = tiny_skia::Pixmap::new(3840, 2160).unwrap();
        let mut objs = Vec::new();
        for i in 0..12 {
            let x = 100.0 + i as f32 * 250.0;
            objs.push(Obj { id: i, kind: Kind::Shape { rect: Rect::from_min_size(pos2(x, 300.0), eframe::egui::vec2(200.0, 150.0)), shape: ShapeKind::Rect, fill: None }, color: Rgba::RED, width: 6.0, dashed: false, shadow: true, opacity: 1.0, rot: 0.0 });
        }
        let t = std::time::Instant::now();
        for _ in 0..5 { let pm = compose(&base, &objs, &RenderOpts { hide: None, base_override: None }); let v = pm.data().to_vec(); std::hint::black_box(v); }
        eprintln!("whole picture each move: {:.1} ms", t.elapsed().as_secs_f64() * 1000.0 / 5.0);
        let t = std::time::Instant::now();
        for _ in 0..5 {
            let o = &objs[3]; let bb = o.bbox(None);
            let mut pm = tiny_skia::Pixmap::new(bb.width() as u32 + 100, bb.height() as u32 + 100).unwrap();
            let mut o2 = o.clone(); o2.translate(-bb.min.to_vec2() + eframe::egui::vec2(50.0, 50.0));
            let mut s = false; draw_object(&mut pm, &o2, 3840.0, 2160.0, &mut s, &[]);
            std::hint::black_box(pm.data().to_vec());
        }
        eprintln!("moving object only: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 5.0);
    }
}
