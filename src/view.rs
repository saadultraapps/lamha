//! Keeping the picture on screen up to date without redrawing all of it.
//!
//! The finished picture (the image with every item drawn on it) is kept. After a change, only the area
//! where items changed is drawn again and sent to the graphics card. A large picture seen zoomed out is
//! shown from a smaller copy (halved `k` times), and a full redraw of a large picture runs on another thread.
use crate::obj::{Kind, Obj};
use crate::render;
use eframe::egui::{pos2, Rect, Vec2};
use std::sync::Arc;
use tiny_skia::{IntRect, Pixmap, PixmapPaint, Transform};

/// The drawn picture and what it was drawn from.
///
/// With nothing drawn on the image, no second picture is kept at all: the screen is made straight from
/// the image itself (`pm` is None). Only once items are drawn on it is there a finished picture (`pm`).
pub struct Drawn {
    pub doc: usize,
    /// the image it was drawn from (the document's own, or a preview)
    pub img: Arc<image::RgbaImage>,
    pub objs: Vec<Obj>,
    /// the image with its items drawn on it; None when there are no items
    pub pm: Option<Pixmap>,
}
impl Drawn {
    pub fn width(&self) -> u32 { self.img.width() }
    pub fn height(&self) -> u32 { self.img.height() }
    /// The colour of one pixel as it shows (straight, not premultiplied)
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        match &self.pm {
            Some(pm) => pm.pixel(x, y).map(|q| { let c = q.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }),
            None => (x < self.img.width() && y < self.img.height()).then(|| self.img.get_pixel(x, y).0),
        }
    }
    /// The screen's copy of area `r`, halved k times
    pub fn shrink(&self, k: u32, r: IntRect) -> (Vec<u8>, u32, u32, u32, u32) {
        match &self.pm {
            Some(pm) => shrink_raw(pm.data(), pm.width(), pm.height(), false, k, r),
            None => shrink_raw(self.img.as_raw(), self.img.width(), self.img.height(), true, k, r),
        }
    }
}

/// What a change needs
pub enum Plan { Nothing, Area(IntRect), Full }

/// How far an item's drawing can reach outside its box: line width, shadow, arrow heads, glow
pub fn reach(o: &Obj) -> Rect {
    let bb = o.bbox(render::text_size(o));
    let mut m = (o.width * 6.0).max(8.0) + 16.0;
    if let Kind::Text { style, .. } = &o.kind {
        m += style.size * 0.3;
        if style.fx.effect > 0 { m += style.size * style.fx.effect_size * 3.0 + style.size * 0.15; }
    }
    if let Kind::Stamp { size, .. } = &o.kind { m += size * 0.2; }
    let bb = if o.rot.abs() > 0.01 { Rect::from_center_size(bb.center(), Vec2::splat(bb.size().length())) } else { bb };
    bb.expand(m)
}

fn to_int(r: Rect, w: u32, h: u32) -> Option<IntRect> {
    let x0 = r.min.x.floor().max(0.0) as i32; let y0 = r.min.y.floor().max(0.0) as i32;
    let x1 = (r.max.x.ceil() as i32).min(w as i32); let y1 = (r.max.y.ceil() as i32).min(h as i32);
    if x1 <= x0 || y1 <= y0 { return None; }
    IntRect::from_ltrb(x0, y0, x1, y1)
}

/// Compare what was drawn with what should be drawn now
pub fn plan(d: Option<&Drawn>, doc: usize, img: &Arc<image::RgbaImage>, base_edit: Option<(usize, usize, IntRect)>, objs: &[Obj]) -> Plan {
    let Some(d) = d else { return Plan::Full };
    if d.doc != doc { return Plan::Full; }
    // the first item drawn needs the finished picture made; the last one removed lets it go
    if d.pm.is_none() != objs.is_empty() { return Plan::Full; }
    let (w, h) = (d.width(), d.height());
    let mut area = Rect::NOTHING;
    if !Arc::ptr_eq(&d.img, img) {
        // the image changed: only one area of it, from the very image drawn last time?
        match base_edit {
            Some((before, after, r)) if before == Arc::as_ptr(&d.img) as usize && after == Arc::as_ptr(img) as usize && img.width() == w && img.height() == h => {
                area = Rect::from_min_size(pos2(r.x() as f32, r.y() as f32), Vec2::new(r.width() as f32, r.height() as f32));
            }
            _ => return Plan::Full,
        }
    }
    let mut changed = |o: &Obj| -> bool {
        // a spotlight darkens all the rest: any change to it redraws everything
        if matches!(o.kind, Kind::Spotlight { .. }) { return true; }
        area = area.union(reach(o));
        false
    };
    // the same items in the same order, except the ones that changed
    let old: std::collections::HashMap<u64, (usize, &Obj)> = d.objs.iter().enumerate().map(|(i, o)| (o.id, (i, o))).collect();
    let mut last_idx = None;
    for o in objs {
        match old.get(&o.id) {
            Some((i, prev)) => {
                if let Some(l) = last_idx { if *i < l { return Plan::Full; } } // order changed
                last_idx = Some(*i);
                if *prev != o { if changed(prev) || changed(o) { return Plan::Full; } }
            }
            None => { if changed(o) { return Plan::Full; } }
        }
    }
    let now: std::collections::HashSet<u64> = objs.iter().map(|o| o.id).collect();
    for o in &d.objs { if !now.contains(&o.id) && changed(o) { return Plan::Full; } }
    if area == Rect::NOTHING || !area.is_positive() { return Plan::Nothing; }
    // a blur that the area touches is drawn again whole, since it spreads what lies under it
    for o in objs { if let Kind::Blur { rect, strength, .. } = &o.kind { let r = Rect::from_two_pos(rect.min, rect.max).expand(strength * 3.0 + 4.0); if r.intersects(area) { area = area.union(r); } } }
    match to_int(area, w, h) {
        None => Plan::Nothing,
        Some(r) => if (r.width() as u64 * r.height() as u64) * 10 > (w as u64 * h as u64) * 4 { Plan::Full } else { Plan::Area(r) },
    }
}

/// Draw everything. With no items nothing is drawn: the image itself is shown.
pub fn full(doc: usize, img: Arc<image::RgbaImage>, objs: Vec<Obj>) -> Drawn {
    let pm = if objs.is_empty() { None } else { let mut pm = render::image_to_pixmap(&img); render::draw_all(&mut pm, &objs); Some(pm) };
    Drawn { doc, img, objs, pm }
}

/// Draw one area again: the image there, then every item that reaches into it
pub fn area(d: &mut Drawn, img: &Arc<image::RgbaImage>, objs: &[Obj], r: IntRect) {
    d.img = img.clone();
    d.objs = objs.to_vec();
    let Some(pm) = d.pm.as_mut() else { return };
    let (w, h) = (pm.width() as f32, pm.height() as f32);
    let rr = Rect::from_min_size(pos2(r.x() as f32, r.y() as f32), Vec2::new(r.width() as f32, r.height() as f32));
    // the image's pixels of that area, made drawable
    let part = image::imageops::crop_imm(&**img, r.x() as u32, r.y() as u32, r.width(), r.height()).to_image();
    let mut sub = render::image_to_pixmap(&part);
    let shift = Vec2::new(-(r.x() as f32), -(r.y() as f32));
    let moved: Vec<Obj> = objs.iter().filter(|o| matches!(o.kind, Kind::Spotlight { .. }) || reach(o).intersects(rr)).map(|o| { let mut o2 = o.clone(); o2.translate(shift); o2 }).collect();
    let mut spot = false;
    for o in &moved { render::draw_object(&mut sub, o, w, h, &mut spot, &moved); }
    pm.draw_pixmap(r.x(), r.y(), sub.as_ref(), &PixmapPaint { blend_mode: tiny_skia::BlendMode::Source, ..Default::default() }, Transform::identity(), None);
}

/// How many times to halve a picture of w x h for the screen: enough detail for this zoom,
/// and never more than about 48 million pixels for the graphics card
pub fn shrink_steps(w: u32, h: u32, screen_px_per_image_px: f32) -> u32 {
    let mut k = 0;
    if (w as u64 * h as u64) > 4_000_000 {
        let need = screen_px_per_image_px.max(0.001);
        while k < 4 && need * (1u32 << (k + 1)) as f32 <= 1.0 { k += 1; }
    }
    while k < 6 && ((w >> k) as u64 * (h >> k) as u64) > 48_000_000 { k += 1; }
    k
}

/// The picture halved k times (averaging each block), as premultiplied RGBA, for the area `r`
/// (made to fit whole blocks). Returns the pixels, their width and height, and where they go in the small picture.
#[cfg(test)]
pub fn shrink(pm: &Pixmap, k: u32, r: IntRect) -> (Vec<u8>, u32, u32, u32, u32) { shrink_raw(pm.data(), pm.width(), pm.height(), false, k, r) }
/// The same from raw RGBA pixels; `straight` when they are not premultiplied yet (an image's own pixels)
pub fn shrink_raw(src: &[u8], w: u32, h: u32, straight: bool, k: u32, r: IntRect) -> (Vec<u8>, u32, u32, u32, u32) {
    let b = 1u32 << k;
    let (sx0, sy0) = (r.x() as u32 / b, r.y() as u32 / b);
    let (sx1, sy1) = ((r.right() as u32).div_ceil(b).min(w.div_ceil(b)), (r.bottom() as u32).div_ceil(b).min(h.div_ceil(b)));
    let (ow, oh) = (sx1 - sx0, sy1 - sy0);
    let pre = |c: u8, a: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
    if k == 0 {
        let mut out = Vec::with_capacity((ow * oh * 4) as usize);
        for y in sy0..sy1 { let s = ((y * w + sx0) * 4) as usize; out.extend_from_slice(&src[s..s + (ow * 4) as usize]); }
        if straight { for p in out.chunks_exact_mut(4) { if p[3] < 255 { p[0] = pre(p[0], p[3]); p[1] = pre(p[1], p[3]); p[2] = pre(p[2], p[3]); } } }
        return (out, ow, oh, sx0, sy0);
    }
    let mut out = vec![0u8; (ow * oh * 4) as usize];
    // rows of the result are made on several threads; each reads its block of source rows straight through
    let row_bytes = (ow * 4) as usize;
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 8);
    let per = (oh as usize).div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for (ci, chunk) in out.chunks_mut(per * row_bytes).enumerate() {
            sc.spawn(move || {
                let mut acc = vec![0u32; row_bytes];
                for (ri, orow) in chunk.chunks_mut(row_bytes).enumerate() {
                    let oy = (ci * per + ri) as u32;
                    let y0 = (sy0 + oy) * b; let y1 = (y0 + b).min(h);
                    acc.iter_mut().for_each(|a| *a = 0);
                    let xs = sx0 * b; let xe = (sx1 * b).min(w);
                    for y in y0..y1 {
                        let row = &src[((y * w + xs) * 4) as usize..((y * w + xe) * 4) as usize];
                        for (xi, px) in row.chunks_exact(4).enumerate() {
                            let o = (xi as u32 / b) as usize * 4;
                            let (r, g, bl) = if straight && px[3] < 255 { (pre(px[0], px[3]), pre(px[1], px[3]), pre(px[2], px[3])) } else { (px[0], px[1], px[2]) };
                            acc[o] += r as u32; acc[o + 1] += g as u32; acc[o + 2] += bl as u32; acc[o + 3] += px[3] as u32;
                        }
                    }
                    let rows = y1 - y0;
                    for ox in 0..ow as usize {
                        let cols = ((xs + (ox as u32 + 1) * b).min(xe)) - (xs + ox as u32 * b);
                        let n = (rows * cols).max(1);
                        for c in 0..4 { orow[ox * 4 + c] = ((acc[ox * 4 + c] + n / 2) / n) as u8; }
                    }
                }
            });
        }
    });
    (out, ow, oh, sx0, sy0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::obj::*;
    fn rect_obj(id: u64, x: f32) -> Obj { Obj { id, kind: Kind::Shape { rect: Rect::from_min_size(pos2(x, 100.0), Vec2::new(80.0, 60.0)), shape: ShapeKind::Rect, fill: None }, color: Rgba::RED, width: 4.0, dashed: false, shadow: true, opacity: 1.0, rot: 0.0 } }
    #[test]
    fn area_redraw_matches_full_redraw() {
        let base = Arc::new(image::RgbaImage::from_pixel(1200, 800, image::Rgba([230, 240, 250, 255])));
        let a = vec![rect_obj(1, 100.0), rect_obj(2, 400.0)];
        let mut d = full(0, base.clone(), a.clone());
        // move the second item: only its old and new places are drawn again
        let mut b = a.clone(); b[1].translate(Vec2::new(150.0, 40.0)); b.push(rect_obj(3, 900.0));
        match plan(Some(&d), 0, &base, None, &b) { Plan::Area(r) => area(&mut d, &base, &b, r), _ => panic!("expected an area") }
        let whole = full(0, base.clone(), b.clone());
        assert_eq!(d.pm.as_ref().unwrap().data(), whole.pm.as_ref().unwrap().data());
        // nothing changed: nothing to do
        assert!(matches!(plan(Some(&d), 0, &base, None, &b), Plan::Nothing));
        // another picture: everything
        assert!(matches!(plan(Some(&d), 1, &base, None, &b), Plan::Full));
        // the image changed in one area only: that area
        let mut img2 = (*base).clone();
        let r = IntRect::from_xywh(50, 50, 100, 80).unwrap();
        for y in 50..130 { for x in 50..150 { img2.put_pixel(x, y, image::Rgba([0, 0, 0, 255])); } }
        let base2 = Arc::new(img2);
        let edit = Some((Arc::as_ptr(&base) as usize, Arc::as_ptr(&base2) as usize, r));
        match plan(Some(&d), 0, &base2, edit, &b) { Plan::Area(a) => area(&mut d, &base2, &b, a), _ => panic!("expected an area") }
        assert_eq!(d.pm.as_ref().unwrap().data(), full(0, base2.clone(), b.clone()).pm.as_ref().unwrap().data());
        // no items: no second picture, and the screen reads the image itself
        let plain = full(0, base2.clone(), Vec::new());
        assert!(plain.pm.is_none());
        assert_eq!(plain.pixel(60, 60), Some([0, 0, 0, 255]));
        assert!(matches!(plan(Some(&plain), 0, &base2, None, &b), Plan::Full));
    }
    #[test]
    fn shrink_halves() {
        let mut pm = Pixmap::new(5, 3).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(200, 100, 50, 255));
        let (px, w, h, _, _) = shrink(&pm, 1, IntRect::from_xywh(0, 0, 5, 3).unwrap());
        assert_eq!((w, h), (3, 2));
        assert_eq!(&px[0..4], &[200, 100, 50, 255]);
        assert_eq!(shrink_steps(8000, 6000, 0.1), 3);
        assert_eq!(shrink_steps(1920, 1080, 0.1), 0);
        // a part of a big picture, halved 3 times, gives the same as averaging by hand
        let mut big = Pixmap::new(100, 60).unwrap();
        for (i, px) in big.data_mut().chunks_exact_mut(4).enumerate() { px[0] = (i % 251) as u8; px[1] = 7; px[2] = 9; px[3] = 255; }
        let r = IntRect::from_xywh(16, 8, 40, 30).unwrap();
        let (px, w, h, sx, sy) = shrink(&big, 3, r);
        assert_eq!((w, h, sx, sy), (5, 4, 2, 1));
        let mut s0 = 0u32; for y in 8..16 { for x in 16..24 { s0 += big.data()[((y * 100 + x) * 4) as usize] as u32; } }
        assert_eq!(px[0] as u32, (s0 + 32) / 64);
    }
}
