//! Raster operations: crop, perspective, merge, colour removal, scroll stitching.
use crate::obj::Rgba;
use eframe::egui::{pos2, Pos2, Rect};
use image::{imageops, Rgba as Px, RgbaImage};

pub fn crop(img: &RgbaImage, r: Rect) -> RgbaImage {
    // allows the rectangle to go past the edges (extra area is transparent)
    let w = r.width().round().max(1.0) as u32; let h = r.height().round().max(1.0) as u32;
    let mut out = RgbaImage::new(w, h);
    let ox = r.min.x.round() as i64; let oy = r.min.y.round() as i64;
    imageops::overlay(&mut out, img, -ox, -oy);
    out
}

pub fn pad(img: &RgbaImage, l: u32, t: u32, r: u32, b: u32, color: Option<Rgba>) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(img.width() + l + r, img.height() + t + b, Px(color.map(|c| c.0).unwrap_or([0, 0, 0, 0])));
    imageops::overlay(&mut out, img, l as i64, t as i64);
    out
}

pub fn resize(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let filter = if w < img.width() { imageops::FilterType::Lanczos3 } else { imageops::FilterType::CatmullRom };
    imageops::resize(img, w.max(1), h.max(1), filter)
}

/// Remove up to 16 colours inside `region` (None = whole image). `tol` 0..100, `soft` 0..100 edge softness.
pub fn remove_colors(img: &RgbaImage, region: Option<Rect>, colors: &[Rgba], tol: f32, soft: f32) -> RgbaImage {
    let mut out = img.clone();
    if colors.is_empty() { return out; }
    let (w, h) = (img.width() as i32, img.height() as i32);
    let r = region.unwrap_or(Rect::from_min_max(pos2(0.0, 0.0), pos2(w as f32, h as f32)));
    let x0 = (r.min.x.floor() as i32).clamp(0, w) as usize; let x1 = (r.max.x.ceil() as i32).clamp(0, w) as usize;
    let y0 = (r.min.y.floor() as i32).clamp(0, h) as usize; let y1 = (r.max.y.ceil() as i32).clamp(0, h) as usize;
    if x1 <= x0 || y1 <= y0 { return out; }
    // compare squared distances: no square root for each pixel and colour
    let t = tol / 100.0 * 441.7; let s = soft / 100.0 * 160.0;
    let (t2, ts2) = (t * t, (t + s) * (t + s));
    let cs: Vec<[f32; 3]> = colors.iter().map(|c| [c.0[0] as f32, c.0[1] as f32, c.0[2] as f32]).collect();
    let stride = w as usize * 4;
    let rows = &mut out.as_mut()[y0 * stride..y1 * stride];
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);
    let per = (y1 - y0).div_ceil(threads).max(1);
    std::thread::scope(|sc| {
        for chunk in rows.chunks_mut(per * stride) {
            let cs = &cs;
            sc.spawn(move || {
                for row in chunk.chunks_mut(stride) {
                    for p in row[x0 * 4..x1 * 4].chunks_exact_mut(4) {
                        let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
                        let mut best = f32::MAX;
                        for c in cs { let d = (r - c[0]) * (r - c[0]) + (g - c[1]) * (g - c[1]) + (b - c[2]) * (b - c[2]); if d < best { best = d; } }
                        if best <= t2 { p[3] = 0; }
                        else if s > 0.0 && best < ts2 { p[3] = (p[3] as f32 * ((best.sqrt() - t) / s)).round() as u8; }
                    }
                }
            });
        }
    });
    out
}

/// Ways to change the colours of a whole picture
pub const COLOR_MODES: &[(&str, &str)] = &[
    ("gray", "Grayscale"), ("bw", "Black and white"), ("sepia", "Sepia"), ("invert", "Negative (invert)"),
    ("warm", "Warm"), ("cool", "Cool"), ("vivid", "More colourful"), ("muted", "Less colourful"),
    ("bright", "Brighter"), ("dark", "Darker"), ("contrast", "More contrast"), ("posterize", "Fewer colours (poster)"),
];
/// Change the colours of `img`. `amount` 0..100 mixes the new look with the old (100 = full);
/// for "bw" it is the split point between black and white instead.
pub fn color_mode(img: &RgbaImage, mode: &str, amount: f32) -> RgbaImage {
    let mut out = img.clone();
    let k = (amount / 100.0).clamp(0.0, 1.0);
    let lum = |r: f32, g: f32, b: f32| 0.299 * r + 0.587 * g + 0.114 * b;
    let f: Box<dyn Fn(f32, f32, f32) -> [f32; 3] + Sync> = match mode {
        "gray" => Box::new(move |r, g, b| { let l = lum(r, g, b); [l, l, l] }),
        "bw" => { let cut = 255.0 * k; Box::new(move |r, g, b| { let v = if lum(r, g, b) >= cut { 255.0 } else { 0.0 }; [v, v, v] }) }
        "sepia" => Box::new(|r, g, b| [0.393 * r + 0.769 * g + 0.189 * b, 0.349 * r + 0.686 * g + 0.168 * b, 0.272 * r + 0.534 * g + 0.131 * b]),
        "invert" => Box::new(|r, g, b| [255.0 - r, 255.0 - g, 255.0 - b]),
        "warm" => Box::new(|r, g, b| [r * 1.12 + 8.0, g * 1.03, b * 0.85]),
        "cool" => Box::new(|r, g, b| [r * 0.87, g * 1.0, b * 1.14 + 8.0]),
        "vivid" => Box::new(move |r, g, b| { let l = lum(r, g, b); [l + (r - l) * 1.6, l + (g - l) * 1.6, l + (b - l) * 1.6] }),
        "muted" => Box::new(move |r, g, b| { let l = lum(r, g, b); [l + (r - l) * 0.45, l + (g - l) * 0.45, l + (b - l) * 0.45] }),
        "bright" => Box::new(|r, g, b| [r * 1.25 + 12.0, g * 1.25 + 12.0, b * 1.25 + 12.0]),
        "dark" => Box::new(|r, g, b| [r * 0.75, g * 0.75, b * 0.75]),
        "contrast" => Box::new(|r, g, b| [(r - 128.0) * 1.4 + 128.0, (g - 128.0) * 1.4 + 128.0, (b - 128.0) * 1.4 + 128.0]),
        "posterize" => Box::new(|r, g, b| { let q = |v: f32| ((v / 255.0 * 3.0).round() / 3.0) * 255.0; [q(r), q(g), q(b)] }),
        _ => return out,
    };
    // black and white is all or nothing: the amount sets where the split is
    let mix = if mode == "bw" { 1.0 } else { k };
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 16);
    let data = out.as_mut();
    let per = (data.len() / 4).div_ceil(threads).max(1) * 4;
    std::thread::scope(|sc| {
        for chunk in data.chunks_mut(per) {
            let f = &f;
            sc.spawn(move || {
                for p in chunk.chunks_exact_mut(4) {
                    let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
                    let n = f(r, g, b);
                    p[0] = (r + (n[0] - r) * mix).round().clamp(0.0, 255.0) as u8;
                    p[1] = (g + (n[1] - g) * mix).round().clamp(0.0, 255.0) as u8;
                    p[2] = (b + (n[2] - b) * mix).round().clamp(0.0, 255.0) as u8;
                }
            });
        }
    });
    out
}

/// Trim fully transparent borders
pub fn alpha_bounds(img: &RgbaImage) -> Option<Rect> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in img.enumerate_pixels() { if p[3] > 8 { x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x); y1 = y1.max(y); } }
    if x0 == u32::MAX { return None; }
    Some(Rect::from_min_max(pos2(x0 as f32, y0 as f32), pos2(x1 as f32 + 1.0, y1 as f32 + 1.0)))
}

// ------------------------------------------------------------------ perspective
fn solve8(mut a: [[f64; 8]; 8], mut b: [f64; 8]) -> [f64; 8] {
    for i in 0..8 {
        let mut m = i; for r in i + 1..8 { if a[r][i].abs() > a[m][i].abs() { m = r; } }
        a.swap(i, m); b.swap(i, m);
        for r in i + 1..8 { let f = a[r][i] / a[i][i]; for c in i..8 { a[r][c] -= f * a[i][c]; } b[r] -= f * b[i]; }
    }
    let mut x = [0.0; 8];
    for i in (0..8).rev() { let mut s = b[i]; for c in i + 1..8 { s -= a[i][c] * x[c]; } x[i] = s / a[i][i]; }
    x
}
fn homography(from: &[Pos2; 4], to: &[Pos2; 4]) -> [f64; 9] {
    let mut a = [[0.0; 8]; 8]; let mut b = [0.0; 8];
    for i in 0..4 {
        let (x, y) = (from[i].x as f64, from[i].y as f64); let (u, v) = (to[i].x as f64, to[i].y as f64);
        a[i * 2] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y]; b[i * 2] = u;
        a[i * 2 + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y]; b[i * 2 + 1] = v;
    }
    let h = solve8(a, b);
    [h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0]
}
pub fn quad_size(q: &[Pos2; 4]) -> (u32, u32) {
    let d = |a: Pos2, b: Pos2| (a - b).length();
    (d(q[0], q[1]).max(d(q[3], q[2])).round().max(1.0) as u32, d(q[0], q[3]).max(d(q[1], q[2])).round().max(1.0) as u32)
}
/// quad: top-left, top-right, bottom-right, bottom-left
pub fn warp_perspective(src: &RgbaImage, quad: &[Pos2; 4]) -> RgbaImage {
    let (w, h) = quad_size(quad);
    let dst = [pos2(0.0, 0.0), pos2(w as f32, 0.0), pos2(w as f32, h as f32), pos2(0.0, h as f32)];
    let m = homography(&dst, quad);
    let (sw, sh) = (src.width() as i64, src.height() as i64);
    let mut out = RgbaImage::new(w, h);
    let raw = src.as_raw();
    for v in 0..h {
        for u in 0..w {
            let (uu, vv) = (u as f64 + 0.5, v as f64 + 0.5);
            let den = m[6] * uu + m[7] * vv + 1.0;
            let x = (m[0] * uu + m[1] * vv + m[2]) / den - 0.5; let y = (m[3] * uu + m[4] * vv + m[5]) / den - 0.5;
            if x < -1.0 || y < -1.0 || x > sw as f64 || y > sh as f64 { continue; }
            let x0 = x.floor() as i64; let y0 = y.floor() as i64; let fx = x - x0 as f64; let fy = y - y0 as f64;
            let cx = |v: i64| v.clamp(0, sw - 1) as usize; let cy = |v: i64| v.clamp(0, sh - 1) as usize;
            let idx = |xx: usize, yy: usize| (yy * sw as usize + xx) * 4;
            let (p00, p10, p01, p11) = (idx(cx(x0), cy(y0)), idx(cx(x0 + 1), cy(y0)), idx(cx(x0), cy(y0 + 1)), idx(cx(x0 + 1), cy(y0 + 1)));
            let mut px = [0u8; 4];
            for c in 0..4 {
                let val = (raw[p00 + c] as f64 * (1.0 - fx) + raw[p10 + c] as f64 * fx) * (1.0 - fy) + (raw[p01 + c] as f64 * (1.0 - fx) + raw[p11 + c] as f64 * fx) * fy;
                px[c] = val.round().clamp(0.0, 255.0) as u8;
            }
            out.put_pixel(u, v, Px(px));
        }
    }
    out
}

/// Draw `src` stretched onto a free four-corner shape (TL, TR, BR, BL). Returns the picture
/// covering the shape's bounding box and where that box starts.
pub fn warp_into(src: &RgbaImage, quad: &[Pos2; 4]) -> Option<(RgbaImage, i32, i32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in quad { x0 = x0.min(p.x); y0 = y0.min(p.y); x1 = x1.max(p.x); y1 = y1.max(p.y); }
    let (ox, oy) = (x0.floor() as i32, y0.floor() as i32);
    let (w, h) = ((x1.ceil() as i32 - ox).max(1) as u32, (y1.ceil() as i32 - oy).max(1) as u32);
    if w > 20000 || h > 20000 { return None; }
    let (sw, sh) = (src.width() as f64, src.height() as f64);
    let corners = [pos2(0.0, 0.0), pos2(sw as f32, 0.0), pos2(sw as f32, sh as f32), pos2(0.0, sh as f32)];
    let m = homography(quad, &corners);
    let raw = src.as_raw();
    let (iw, ih) = (src.width() as i64, src.height() as i64);
    let mut out = RgbaImage::new(w, h);
    for v in 0..h {
        for u in 0..w {
            let (xx, yy) = (u as f64 + ox as f64 + 0.5, v as f64 + oy as f64 + 0.5);
            let den = m[6] * xx + m[7] * yy + 1.0;
            if den.abs() < 1e-9 { continue; }
            let sx = (m[0] * xx + m[1] * yy + m[2]) / den; let sy = (m[3] * xx + m[4] * yy + m[5]) / den;
            if sx < -1.0 || sy < -1.0 || sx > sw + 1.0 || sy > sh + 1.0 { continue; }
            // soft edge, about one source pixel wide
            let cov = (sx + 0.5).min(sw - sx + 0.5).min(sy + 0.5).min(sh - sy + 0.5).clamp(0.0, 1.0);
            if cov <= 0.0 { continue; }
            let (x, y) = (sx - 0.5, sy - 0.5);
            let xi = x.floor() as i64; let yi = y.floor() as i64; let fx = x - xi as f64; let fy = y - yi as f64;
            let cx = |q: i64| q.clamp(0, iw - 1) as usize; let cy = |q: i64| q.clamp(0, ih - 1) as usize;
            let idx = |a: usize, b: usize| (b * iw as usize + a) * 4;
            let (p00, p10, p01, p11) = (idx(cx(xi), cy(yi)), idx(cx(xi + 1), cy(yi)), idx(cx(xi), cy(yi + 1)), idx(cx(xi + 1), cy(yi + 1)));
            let mut px = [0u8; 4];
            for c in 0..4 {
                let val = (raw[p00 + c] as f64 * (1.0 - fx) + raw[p10 + c] as f64 * fx) * (1.0 - fy) + (raw[p01 + c] as f64 * (1.0 - fx) + raw[p11 + c] as f64 * fx) * fy;
                px[c] = val.round().clamp(0.0, 255.0) as u8;
            }
            px[3] = (px[3] as f64 * cov).round() as u8;
            out.put_pixel(u, v, Px(px));
        }
    }
    Some((out, ox, oy))
}

/// Find a document that stands out from its background (returns TL, TR, BR, BL)
pub fn detect_quad(src: &RgbaImage) -> Option<[Pos2; 4]> {
    let k = (360.0 / src.width().max(src.height()) as f32).min(1.0);
    let (w, h) = (((src.width() as f32 * k) as u32).max(8), ((src.height() as f32 * k) as u32).max(8));
    let sm = imageops::blur(&imageops::resize(src, w, h, imageops::FilterType::Triangle), 1.2);
    let (wi, hi) = (w as usize, h as usize);
    let mut bg = [0.0f32; 3]; let mut n = 0.0;
    let mut add = |x: u32, y: u32| { let p = sm.get_pixel(x, y); for c in 0..3 { bg[c] += p[c] as f32; } n += 1.0; };
    for x in 0..w { add(x, 0); add(x, h - 1); }
    for y in 0..h { add(0, y); add(w - 1, y); }
    for c in bg.iter_mut() { *c /= n; }
    let bl = 0.299 * bg[0] + 0.587 * bg[1] + 0.114 * bg[2];
    let mut dist = vec![0.0f32; wi * hi]; let mut maxd = 1.0f32;
    for (x, y, p) in sm.enumerate_pixels() {
        let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
        let lum = 0.299 * r + 0.587 * g + 0.114 * b;
        let d = ((r - bg[0]).powi(2) + (g - bg[1]).powi(2) + (b - bg[2]).powi(2)).sqrt() + (lum - bl).max(0.0) * 0.5;
        dist[y as usize * wi + x as usize] = d; maxd = maxd.max(d);
    }
    let mut hist = [0u32; 256];
    for d in &dist { hist[((d / maxd) * 255.0) as usize] += 1; }
    let total = (wi * hi) as f64;
    let sum: f64 = (0..256).map(|i| i as f64 * hist[i] as f64).sum();
    let (mut sum_b, mut w_b, mut best, mut th) = (0.0, 0.0, 0.0, 128usize);
    for t in 0..256 {
        w_b += hist[t] as f64; if w_b == 0.0 { continue; } let w_f = total - w_b; if w_f == 0.0 { break; }
        sum_b += t as f64 * hist[t] as f64; let mb = sum_b / w_b; let mf = (sum - sum_b) / w_f;
        let between = w_b * w_f * (mb - mf).powi(2); if between > best { best = between; th = t; }
    }
    let mask: Vec<bool> = dist.iter().map(|d| (d / maxd * 255.0) as usize > th).collect();
    let mut lab = vec![0u32; wi * hi]; let mut cur = 0; let (mut best_lab, mut best_size) = (0, 0usize);
    let mut stack = Vec::new();
    for i in 0..wi * hi {
        if !mask[i] || lab[i] != 0 { continue; }
        cur += 1; lab[i] = cur; stack.push(i); let mut size = 0;
        while let Some(p) = stack.pop() {
            size += 1; let x = p % wi; let y = p / wi;
            let mut push = |q: usize| { if mask[q] && lab[q] == 0 { lab[q] = cur; stack.push(q); } };
            if x > 0 { push(p - 1) } if x + 1 < wi { push(p + 1) } if y > 0 { push(p - wi) } if y + 1 < hi { push(p + wi) }
        }
        if size > best_size { best_size = size; best_lab = cur; }
    }
    let frac = best_size as f32 / (wi * hi) as f32;
    if !(0.08..=0.98).contains(&frac) { return None; }
    let (mut tl, mut tr, mut br, mut bl2) = (pos2(0.0, 0.0), pos2(0.0, 0.0), pos2(0.0, 0.0), pos2(0.0, 0.0));
    let (mut m_tl, mut m_tr, mut m_br, mut m_bl) = (f32::MAX, f32::MIN, f32::MIN, f32::MAX);
    for i in 0..wi * hi {
        if lab[i] != best_lab { continue; }
        let (x, y) = ((i % wi) as f32, (i / wi) as f32);
        if x + y < m_tl { m_tl = x + y; tl = pos2(x, y); }
        if x + y > m_br { m_br = x + y; br = pos2(x, y); }
        if x - y > m_tr { m_tr = x - y; tr = pos2(x, y); }
        if x - y < m_bl { m_bl = x - y; bl2 = pos2(x, y); }
    }
    let (sx, sy) = (src.width() as f32 / w as f32, src.height() as f32 / h as f32);
    let f = |p: Pos2| pos2((p.x + 0.5) * sx, (p.y + 0.5) * sy);
    Some([f(tl), f(tr), f(br), f(bl2)])
}

// ------------------------------------------------------------------ merge
#[derive(Clone, Copy, PartialEq)]
pub enum MergeDir { Horizontal, Vertical, Grid }
pub fn merge(imgs: &[&RgbaImage], dir: MergeDir, cols: usize, gap: u32, padding: u32, bg: Option<Rgba>, equal: bool) -> Option<RgbaImage> {
    if imgs.is_empty() { return None; }
    let mut sizes: Vec<(f32, f32)> = imgs.iter().map(|i| (i.width() as f32, i.height() as f32)).collect();
    let maxw = sizes.iter().map(|s| s.0).fold(0.0, f32::max); let maxh = sizes.iter().map(|s| s.1).fold(0.0, f32::max);
    if equal {
        for s in sizes.iter_mut() {
            *s = match dir { MergeDir::Horizontal => (s.0 * maxh / s.1, maxh), MergeDir::Vertical => (maxw, s.1 * maxw / s.0), MergeDir::Grid => { let k = (maxw / s.0).min(maxh / s.1); (s.0 * k, s.1 * k) } };
        }
    }
    let g = gap as f32; let mut pos = Vec::new();
    let (w, h);
    match dir {
        MergeDir::Horizontal => {
            h = sizes.iter().map(|s| s.1).fold(0.0, f32::max); w = sizes.iter().map(|s| s.0).sum::<f32>() + g * (sizes.len() - 1) as f32;
            let mut x = 0.0; for s in &sizes { pos.push((x, (h - s.1) / 2.0)); x += s.0 + g; }
        }
        MergeDir::Vertical => {
            w = sizes.iter().map(|s| s.0).fold(0.0, f32::max); h = sizes.iter().map(|s| s.1).sum::<f32>() + g * (sizes.len() - 1) as f32;
            let mut y = 0.0; for s in &sizes { pos.push(((w - s.0) / 2.0, y)); y += s.1 + g; }
        }
        MergeDir::Grid => {
            let cols = cols.clamp(1, sizes.len()); let rows = sizes.len().div_ceil(cols);
            let cw = sizes.iter().map(|s| s.0).fold(0.0, f32::max); let ch = sizes.iter().map(|s| s.1).fold(0.0, f32::max);
            w = cols as f32 * cw + g * (cols - 1) as f32; h = rows as f32 * ch + g * (rows - 1) as f32;
            for (i, s) in sizes.iter().enumerate() { let (c, r) = (i % cols, i / cols); pos.push((c as f32 * (cw + g) + (cw - s.0) / 2.0, r as f32 * (ch + g) + (ch - s.1) / 2.0)); }
        }
    }
    let p = padding as f32;
    let mut out = RgbaImage::from_pixel((w + p * 2.0).round() as u32, (h + p * 2.0).round() as u32, Px(bg.map(|c| c.0).unwrap_or([0, 0, 0, 0])));
    for (i, img) in imgs.iter().enumerate() {
        let (sw, sh) = sizes[i];
        let scaled;
        let src: &RgbaImage = if (sw.round() as u32, sh.round() as u32) != img.dimensions() { scaled = resize(img, sw.round() as u32, sh.round() as u32); &scaled } else { img };
        imageops::overlay(&mut out, src, (pos[i].0 + p).round() as i64, (pos[i].1 + p).round() as i64);
    }
    Some(out)
}

// ------------------------------------------------------------------ frame
/// Border of `t` pixels, optional rounded corners and a soft drop shadow. Returns the picture
/// and where the old top-left corner now is.
pub fn frame(img: &RgbaImage, t: u32, color: Rgba, radius: f32, shadow: bool) -> (RgbaImage, u32) {
    let (w, h) = (img.width() + 2 * t, img.height() + 2 * t);
    let mut out = RgbaImage::from_pixel(w, h, Px(color.0));
    imageops::overlay(&mut out, img, t as i64, t as i64);
    if radius > 0.5 {
        let r = radius.min(w.min(h) as f32 / 2.0);
        let (wf, hf) = (w as f32, h as f32);
        for (x, y, p) in out.enumerate_pixels_mut() {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let cx = if fx < r { r } else if fx > wf - r { wf - r } else { continue };
            let cy = if fy < r { r } else if fy > hf - r { hf - r } else { continue };
            let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let cov = (r - d + 0.5).clamp(0.0, 1.0);
            p[3] = (p[3] as f32 * cov).round() as u8;
        }
    }
    if !shadow { return (out, t); }
    let m = ((w.min(h) as f32) * 0.05).clamp(12.0, 60.0) as u32;
    let (sw, sh) = (w + 2 * m, h + 2 * m);
    // shadow from the picture's own outline, blurred
    let mut a = vec![0f32; (sw * sh) as usize];
    let dy = m / 3;
    for (x, y, p) in out.enumerate_pixels() { let (xx, yy) = (x + m, y + m + dy); if yy < sh { a[(yy * sw + xx) as usize] = p[3] as f32 / 255.0; } }
    let rad = (m / 2).max(2) as i32;
    for _ in 0..3 {
        let mut b = vec![0f32; a.len()];
        for y in 0..sh as i32 { let mut acc = 0.0; for x in -rad..sw as i32 + rad {
            let add = if x + rad < sw as i32 && x + rad >= 0 { a[(y as u32 * sw + (x + rad) as u32) as usize] } else { 0.0 };
            let sub = if x - rad - 1 >= 0 && x - rad - 1 < sw as i32 { a[(y as u32 * sw + (x - rad - 1) as u32) as usize] } else { 0.0 };
            acc += add - sub; if x >= 0 && x < sw as i32 { b[(y as u32 * sw + x as u32) as usize] = acc / (2 * rad + 1) as f32; } } }
        let mut c = vec![0f32; a.len()];
        for x in 0..sw as i32 { let mut acc = 0.0; for y in -rad..sh as i32 + rad {
            let add = if y + rad < sh as i32 && y + rad >= 0 { b[((y + rad) as u32 * sw + x as u32) as usize] } else { 0.0 };
            let sub = if y - rad - 1 >= 0 && y - rad - 1 < sh as i32 { b[((y - rad - 1) as u32 * sw + x as u32) as usize] } else { 0.0 };
            acc += add - sub; if y >= 0 && y < sh as i32 { c[(y as u32 * sw + x as u32) as usize] = acc / (2 * rad + 1) as f32; } } }
        a = c;
    }
    let mut res = RgbaImage::new(sw, sh);
    for (i, p) in res.pixels_mut().enumerate() { *p = Px([0, 0, 0, (a[i] * 0.42 * 255.0).round().clamp(0.0, 255.0) as u8]); }
    imageops::overlay(&mut res, &out, m as i64, m as i64);
    (res, t + m)
}

/// Width and height of the biggest straight rectangle inside a w x h picture turned by deg
pub fn rotated_inner_size(w: f32, h: f32, deg: f32) -> (f32, f32) {
    if w <= 0.0 || h <= 0.0 { return (0.0, 0.0); }
    let t = deg.to_radians();
    let (sa, ca) = (t.sin().abs(), t.cos().abs());
    let wide = w >= h;
    let (long, short) = if wide { (w, h) } else { (h, w) };
    if short <= 2.0 * sa * ca * long || (sa - ca).abs() < 1e-6 {
        let x = 0.5 * short;
        if wide { (x / sa.max(1e-6), x / ca.max(1e-6)) } else { (x / ca.max(1e-6), x / sa.max(1e-6)) }
    } else {
        let c2 = ca * ca - sa * sa;
        ((w * ca - h * sa) / c2, (h * ca - w * sa) / c2)
    }
}
/// Turn a picture by any angle (clockwise for positive degrees), with smooth edges
pub fn rotate_any(img: &RgbaImage, deg: f32, fill: Option<Rgba>, crop_corners: bool) -> RgbaImage {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let t = deg.to_radians(); let (s, c) = t.sin_cos();
    let (mut nw, mut nh) = ((w * c.abs() + h * s.abs()).round().max(1.0), (w * s.abs() + h * c.abs()).round().max(1.0));
    if crop_corners { let (a, b) = rotated_inner_size(w, h, deg); nw = a.floor().max(1.0); nh = b.floor().max(1.0); }
    let f = fill.map(|c| c.0).unwrap_or([0, 0, 0, 0]);
    let fp = [f[0] as f32 * f[3] as f32 / 255.0, f[1] as f32 * f[3] as f32 / 255.0, f[2] as f32 * f[3] as f32 / 255.0, f[3] as f32];
    let (iw, ih) = (img.width() as i64, img.height() as i64);
    let get = |x: i64, y: i64| -> [f32; 4] {
        if x < 0 || y < 0 || x >= iw || y >= ih { return fp; }
        let p = img.get_pixel(x as u32, y as u32).0; let a = p[3] as f32 / 255.0;
        [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a, p[3] as f32]
    };
    let mut out = RgbaImage::new(nw as u32, nh as u32);
    let (cx, cy, ncx, ncy) = (w / 2.0, h / 2.0, nw / 2.0, nh / 2.0);
    for (x, y, px) in out.enumerate_pixels_mut() {
        let (dx, dy) = (x as f32 + 0.5 - ncx, y as f32 + 0.5 - ncy);
        let sx = dx * c + dy * s + cx - 0.5; let sy = -dx * s + dy * c + cy - 0.5;
        let (x0, y0) = (sx.floor(), sy.floor()); let (fx, fy) = (sx - x0, sy - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (a, b, cc, d) = (get(x0, y0), get(x0 + 1, y0), get(x0, y0 + 1), get(x0 + 1, y0 + 1));
        let mut v = [0f32; 4];
        for k in 0..4 { v[k] = (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (cc[k] * (1.0 - fx) + d[k] * fx) * fy; }
        let al = v[3];
        *px = if al < 0.5 { Px([0, 0, 0, 0]) } else { let k = 255.0 / al; Px([(v[0] * k).round().clamp(0.0, 255.0) as u8, (v[1] * k).round().clamp(0.0, 255.0) as u8, (v[2] * k).round().clamp(0.0, 255.0) as u8, al.round().clamp(0.0, 255.0) as u8]) };
    }
    out
}
/// The part of the picture that is not a plain border of one colour
pub fn trim_bounds(img: &RgbaImage, tol: i32) -> Option<Rect> {
    let (w, h) = img.dimensions();
    if w < 3 || h < 3 { return None; }
    let r = img.get_pixel(0, 0).0;
    let differs = |p: &Px<u8>| (0..4).any(|k| (p[k] as i32 - r[k] as i32).abs() > tol);
    let row_has = |y: u32| (0..w).any(|x| differs(img.get_pixel(x, y)));
    let col_has = |x: u32, y0: u32, y1: u32| (y0..y1).any(|y| differs(img.get_pixel(x, y)));
    let top = (0..h).find(|&y| row_has(y))?;
    let bot = (0..h).rev().find(|&y| row_has(y))? + 1;
    let left = (0..w).find(|&x| col_has(x, top, bot))?;
    let right = (0..w).rev().find(|&x| col_has(x, top, bot))? + 1;
    if top == 0 && left == 0 && bot == h && right == w { return None; }
    Some(Rect::from_min_max(pos2(left as f32, top as f32), pos2(right as f32, bot as f32)))
}
/// Fill a rectangle with the colour that surrounds it most (or make it transparent)
pub fn fill_hole(img: &RgbaImage, x: u32, y: u32, w: u32, h: u32, transparent: bool) -> RgbaImage {
    let mut out = img.clone();
    let (iw, ih) = img.dimensions();
    let fill = if transparent { Px([0, 0, 0, 0]) } else {
        let mut count: std::collections::HashMap<[u8; 4], u32> = std::collections::HashMap::new();
        let mut add = |xx: i64, yy: i64| { if xx >= 0 && yy >= 0 && (xx as u32) < iw && (yy as u32) < ih { let p = img.get_pixel(xx as u32, yy as u32).0; *count.entry([p[0] & 0xFC, p[1] & 0xFC, p[2] & 0xFC, p[3]]).or_default() += 1; } };
        let (x0, y0, x1, y1) = (x as i64 - 1, y as i64 - 1, (x + w) as i64, (y + h) as i64);
        for xx in x0..=x1 { add(xx, y0); add(xx, y1); }
        for yy in y0..=y1 { add(x0, yy); add(x1, yy); }
        let best = count.into_iter().max_by_key(|(_, n)| *n).map(|(k, _)| k);
        match best {
            Some(k) => {
                // the real colour, not the rounded one
                let mut exact = None;
                'f: for xx in x0..=x1 { for yy in [y0, y1] { if xx >= 0 && yy >= 0 && (xx as u32) < iw && (yy as u32) < ih { let p = img.get_pixel(xx as u32, yy as u32).0; if [p[0] & 0xFC, p[1] & 0xFC, p[2] & 0xFC, p[3]] == k { exact = Some(p); break 'f; } } } }
                Px(exact.unwrap_or(k))
            }
            None => Px([255, 255, 255, 255]),
        }
    };
    for yy in y..(y + h).min(ih) { for xx in x..(x + w).min(iw) { out.put_pixel(xx, yy, fill); } }
    out
}

// ------------------------------------------------------------------ scrolling capture stitching
const BINS: usize = 48;
/// Each row as a few averaged brightness values, so tiny rendering differences do not matter
fn row_sigs(img: &RgbaImage) -> (Vec<f32>, Vec<f32>) {
    // ignore the right edge (scroll bar) and a thin left edge
    let w = img.width() as usize;
    let x0 = (w / 50).min(8); let x1 = w.saturating_sub((w / 30).max(22)).max(x0 + BINS);
    let x1 = x1.min(w);
    let span = (x1 - x0).max(1);
    let mut sig = vec![0f32; img.height() as usize * BINS];
    let mut detail = vec![0f32; img.height() as usize];
    for (y, row) in img.rows().enumerate() {
        let mut cnt = [0u32; BINS];
        let r = &mut sig[y * BINS..(y + 1) * BINS];
        for (x, p) in row.enumerate() {
            if x < x0 || x >= x1 { continue; }
            let b = ((x - x0) * BINS / span).min(BINS - 1);
            r[b] += 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32; cnt[b] += 1;
        }
        for b in 0..BINS { if cnt[b] > 0 { r[b] /= cnt[b] as f32; } }
        let m = r.iter().sum::<f32>() / BINS as f32;
        detail[y] = r.iter().map(|v| (v - m).abs()).sum::<f32>() / BINS as f32;
    }
    (sig, detail)
}
#[inline]
fn row_diff(a: &[f32], i: usize, b: &[f32], j: usize) -> f32 {
    let (ra, rb) = (&a[i * BINS..(i + 1) * BINS], &b[j * BINS..(j + 1) * BINS]);
    ra.iter().zip(rb).map(|(x, y)| (x - y).abs()).sum::<f32>() / BINS as f32
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shift {
    /// the picture did not change: nothing scrolled, or the end was reached
    Same,
    /// rows top..h-bot moved up by s rows
    Moved { top: usize, bot: usize, s: usize, err: f32 },
    /// it changed but no overlap was found (scrolled too far, or the page redrew)
    NoMatch { best: usize, err: f32, err0: f32 },
}
/// How far the content moved up between two frames of the same size.
pub fn find_shift2(a: &RgbaImage, b: &RgbaImage) -> Shift {
    if a.dimensions() != b.dimensions() { return Shift::NoMatch { best: 0, err: 999.0, err0: 999.0 }; }
    let (sa, da) = row_sigs(a); let (sb, db) = row_sigs(b);
    let h = a.height() as usize;
    let err0 = (0..h).map(|k| row_diff(&sa, k, &sb, k)).sum::<f32>() / h as f32;
    if err0 < 0.35 { return Shift::Same; }
    const STATIC: f32 = 2.0;
    let mut top = 0; while top < h && row_diff(&sa, top, &sb, top) < STATIC { top += 1; }
    let mut bot = 0; while bot < h - top && row_diff(&sa, h - 1 - bot, &sb, h - 1 - bot) < STATIC { bot += 1; }
    // sticky bars are rarely taller than a third of the view
    top = top.min(h / 3); bot = bot.min(h / 3);
    let mid = h - top - bot;
    if mid < 24 { return Shift::NoMatch { best: 0, err: 999.0, err0 }; }
    let min_overlap = 12usize;
    let (mut best_s, mut best_err) = (0usize, f32::MAX);
    let mut diffs: Vec<f32> = Vec::with_capacity(256);
    for s in 1..=mid - min_overlap {
        let overlap = mid - s;
        let step = (overlap / 240).max(1);
        let mut inf = 0usize;
        diffs.clear();
        let mut k = 0;
        while k < overlap {
            let (ia, ib) = (top + s + k, top + k);
            diffs.push(row_diff(&sa, ia, &sb, ib));
            if da[ia] > 6.0 || db[ib] > 6.0 { inf += 1; }
            k += step;
        }
        // a match on blank rows alone proves nothing
        if inf < 3 { continue; }
        // leave out the worst quarter: rows under a fixed button, a fade or a floating box
        diffs.sort_by(|x, y| x.partial_cmp(y).unwrap());
        let keep = (diffs.len() * 3 / 4).max(1);
        let e = diffs[..keep].iter().sum::<f32>() / keep as f32;
        // small overlaps are easier to match by chance
        let e = e * (1.0 + 6.0 / overlap as f32);
        if e < best_err { best_err = e; best_s = s; }
    }
    if best_s == 0 || best_err > 14.0 || best_err > err0 * 0.5 { return Shift::NoMatch { best: best_s, err: best_err, err0 }; }
    // check the neighbours on every pixel, so text lines meet exactly
    let full = |s: usize| -> f32 {
        let overlap = mid - s; let step = (overlap / 160).max(1);
        let mut v: Vec<f32> = Vec::new(); let mut k = 0;
        while k < overlap {
            let (ra, rb) = (a.rows().nth(top + s + k), b.rows().nth(top + k));
            if let (Some(ra), Some(rb)) = (ra, rb) { v.push(ra.zip(rb).map(|(p, q)| (p[0] as i32 - q[0] as i32).abs() + (p[1] as i32 - q[1] as i32).abs() + (p[2] as i32 - q[2] as i32).abs()).sum::<i32>() as f32); }
            k += step;
        }
        v.sort_by(|x, y| x.partial_cmp(y).unwrap());
        let keep = (v.len() * 3 / 4).max(1);
        v[..keep].iter().sum::<f32>() / keep as f32
    };
    let mut best = (best_s, full(best_s));
    for c in [best_s.saturating_sub(2), best_s.saturating_sub(1), best_s + 1, best_s + 2] {
        if c >= 1 && c + min_overlap <= mid { let e = full(c); if e < best.1 { best = (c, e); } }
    }
    Shift::Moved { top, bot, s: best.0, err: best_err }
}
/// Join frames captured while scrolling down; moves[i] says how frames[i+1] follows frames[i].
/// Each join is made in the middle of the shared part, on a quiet row, away from fades and floating boxes.
pub fn stitch_moves(frames: &[RgbaImage], moves: &[(usize, usize, usize)]) -> Option<RgbaImage> {
    let first = frames.first()?;
    let (w, h) = (first.width(), first.height() as usize);
    let n = frames.len().min(moves.len() + 1);
    if frames[..n].iter().any(|f| f.width() != w || f.height() as usize != h) { return None; }
    let sigs: Vec<(Vec<f32>, Vec<f32>)> = frames[..n].iter().map(row_sigs).collect();
    let mut segs: Vec<(usize, usize, usize)> = Vec::new();
    let mut start = 0usize;
    for i in 0..n - 1 {
        let (top, bot, s) = moves[i];
        let (sa, da) = &sigs[i]; let (sb, _) = &sigs[i + 1];
        let lo = (top + s).max(start + 1);
        let hi = h - bot;
        let seam = if lo + 3 >= hi { hi.max(start + 1).min(h) } else {
            let len = hi - lo;
            let margin = (len / 8).min(24);
            let (a0, a1) = if lo + margin < hi - margin { (lo + margin, hi - margin) } else { (lo, hi) };
            let cost = |y: usize| row_diff(sa, y, sb, y - s) + 0.08 * da[y];
            let centre = (a0 + a1) as f32 / 2.0;
            let mut best = (a0, f32::MAX);
            for y in a0..a1 {
                let (y0, y1) = (y.saturating_sub(3).max(lo), (y + 4).min(hi));
                let c = (y0..y1).map(cost).sum::<f32>() / (y1 - y0) as f32 + 4.0 * (y as f32 - centre).abs() / len as f32;
                if c < best.1 { best = (y, c); }
            }
            best.0
        };
        segs.push((i, start, seam));
        start = seam - s;
    }
    segs.push((n - 1, start, h));
    let total: usize = segs.iter().map(|(_, a, b)| b.saturating_sub(*a)).sum();
    let rowlen = w as usize * 4;
    let mut out = RgbaImage::new(w, total as u32);
    let mut y = 0;
    for (i, a, b) in segs { if b <= a { continue; } let src = frames[i].as_raw(); out.as_mut()[y * rowlen..(y + b - a) * rowlen].copy_from_slice(&src[a * rowlen..b * rowlen]); y += b - a; }
    clean_scrollbar(&mut out, &frames[..n], moves);
    Some(out)
}
/// The scroll bar's handle sits in a different place on every frame; paint its column with the track colour
fn clean_scrollbar(out: &mut RgbaImage, frames: &[RgbaImage], moves: &[(usize, usize, usize)]) {
    if frames.len() < 2 { return; }
    let (w, h) = (frames[0].width() as usize, frames[0].height() as usize);
    if w < 80 { return; }
    let lum = |p: &Px<u8>| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
    let mut cd = vec![0f32; w]; let mut cnt = 0f32;
    for (i, &(top, bot, s)) in moves.iter().enumerate().take(frames.len() - 1) {
        let (a, b) = (&frames[i], &frames[i + 1]);
        let mid = h - top - bot; if s >= mid { continue; }
        let overlap = mid - s; let step = (overlap / 120).max(1);
        let mut k = 0;
        while k < overlap {
            let d: Vec<f32> = (0..w).map(|x| (lum(a.get_pixel(x as u32, (top + s + k) as u32)) - lum(b.get_pixel(x as u32, (top + k) as u32))).abs()).collect();
            // only rows where the page itself lines up, not rows under a fade or a floating box
            if d[..w - 30].iter().sum::<f32>() / ((w - 30) as f32) < 3.0 { for x in 0..w { cd[x] += d[x]; } cnt += 1.0; }
            k += step;
        }
    }
    if cnt == 0.0 { return; }
    for v in cd.iter_mut() { *v /= cnt; }
    let mut body: Vec<f32> = cd[..w - 30].to_vec(); body.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let med = body[body.len() / 2];
    let edge = w - 24;
    let Some(sbx) = (edge..w).find(|&x| cd[x] > med + 6.0) else { return };
    let top0 = moves[0].0;
    for x in sbx..w {
        // the colour seen most along this column in the first frame is the track
        let mut count: std::collections::HashMap<[u8; 4], u32> = std::collections::HashMap::new();
        for yy in top0..h { *count.entry(frames[0].get_pixel(x as u32, yy as u32).0).or_default() += 1; }
        let Some((c, _)) = count.into_iter().max_by_key(|(_, n)| *n) else { continue };
        for yy in top0..out.height() as usize { out.put_pixel(x as u32, yy as u32, Px(c)); }
    }
}
/// Stitch frames captured while scrolling down
#[allow(dead_code)]
pub fn stitch(frames: &[RgbaImage]) -> Option<RgbaImage> {
    let mut keep = vec![frames.first()?.clone()]; let mut moves = Vec::new();
    for f in &frames[1..] { if let Shift::Moved { top, bot, s, .. } = find_shift2(keep.last().unwrap(), f) { moves.push((top, bot, s)); keep.push(f.clone()); } }
    stitch_moves(&keep, &moves)
}

#[cfg(test)]
mod tests {
    #[test]
    fn color_modes_work() {
        let mut img = image::RgbaImage::new(4, 1);
        img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255])); img.put_pixel(1, 0, image::Rgba([20, 20, 20, 255])); img.put_pixel(2, 0, image::Rgba([240, 240, 240, 128])); img.put_pixel(3, 0, image::Rgba([0, 0, 255, 255]));
        let g = super::color_mode(&img, "gray", 100.0); let p = g.get_pixel(0, 0).0; assert!(p[0] == p[1] && p[1] == p[2]);
        let bw = super::color_mode(&img, "bw", 50.0); assert_eq!(bw.get_pixel(1, 0).0, [0, 0, 0, 255]); assert_eq!(bw.get_pixel(2, 0).0, [255, 255, 255, 128]);
        let inv = super::color_mode(&img, "invert", 100.0); assert_eq!(inv.get_pixel(0, 0).0, [0, 255, 255, 255]);
        let half = super::color_mode(&img, "invert", 50.0); assert_eq!(half.get_pixel(0, 0).0[0], 128);
        let cols: Vec<crate::obj::Rgba> = (0..16).map(|i| crate::obj::Rgba([i * 10, 0, 0, 255])).collect();
        let rm = super::remove_colors(&img, None, &cols, 10.0, 0.0); assert_eq!(rm.get_pixel(1, 0).0[3], 0); assert_eq!(rm.get_pixel(3, 0).0[3], 255);
    }
    use super::*;
    fn tall() -> RgbaImage {
        let mut img = RgbaImage::new(300, 3000);
        for (x, y, p) in img.enumerate_pixels_mut() {
            // not repeating, like real page content
            let mut z = (y as u64).wrapping_mul(0x9E3779B97F4A7C15) ^ ((x / 20) as u64).wrapping_mul(0xBF58476D1CE4E5B9);
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9); z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB); z ^= z >> 31;
            *p = Px([(z & 0xFF) as u8, ((z >> 8) & 0xFF) as u8, ((z >> 16) & 0xFF) as u8, 255]);
        }
        img
    }
    #[test]
    fn frame_rounds_corners_and_adds_shadow() {
        let img = RgbaImage::from_pixel(100, 60, Px([200, 10, 10, 255]));
        let (out, off) = frame(&img, 10, Rgba([255, 255, 255, 255]), 20.0, false);
        assert_eq!((out.width(), out.height(), off), (120, 80, 10));
        assert_eq!(out.get_pixel(0, 0)[3], 0);
        assert_eq!(out.get_pixel(60, 40)[0], 200);
        let (out2, off2) = frame(&img, 10, Rgba([255, 255, 255, 255]), 0.0, true);
        assert!(out2.width() > 120 && off2 > 10);
        assert!(out2.get_pixel(out2.width() / 2, out2.height() - 3)[3] < 255);
    }
    #[test]
    fn stitch_with_sticky_header_and_scrollbar() {
        let page = tall();
        let (vh, header) = (600u32, 50u32);
        let mut frames = Vec::new();
        let mut off = 0u32;
        loop {
            let mut f = RgbaImage::new(300, vh);
            for y in 0..vh {
                for x in 0..300 {
                    let px = if y < header { Px([10, 20, 30, 255]) } else if x >= 285 { Px([((off / 7) % 255) as u8, 0, 0, 255]) } else { *page.get_pixel(x, (off + y - header).min(2999)) };
                    f.put_pixel(x, y, px);
                }
            }
            frames.push(f);
            if off + vh - header >= 3000 { break; }
            off = (off + 337).min(3000 - (vh - header));
        }
        let out = stitch(&frames).unwrap();
        assert_eq!(out.height(), header + 3000, "stitched height");
        for y in [0u32, 500, 1500, 2999] { assert_eq!(out.get_pixel(100, header + y), page.get_pixel(100, y)); }
    }
    #[test]
    fn stitch_with_noise_and_big_steps() {
        // slightly different pixels on every frame (like a 125% screen) and only ~40 rows of overlap
        let page = tall();
        let vh = 560u32;
        let mut frames = Vec::new();
        let mut off = 0u32; let mut seed = 7u32;
        loop {
            let mut f = RgbaImage::new(300, vh);
            for y in 0..vh { for x in 0..300 {
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                let n = ((seed >> 16) % 7) as i32 - 3;
                let p = page.get_pixel(x, (off + y).min(2999));
                f.put_pixel(x, y, Px([(p[0] as i32 + n).clamp(0, 255) as u8, (p[1] as i32 + n).clamp(0, 255) as u8, (p[2] as i32 + n).clamp(0, 255) as u8, 255]));
            } }
            frames.push(f);
            if off + vh >= 3000 { break; }
            off = (off + 520).min(3000 - vh);
        }
        for i in 1..frames.len() { assert!(matches!(find_shift2(&frames[i - 1], &frames[i]), Shift::Moved { .. }), "frame {}", i); }
        assert_eq!(find_shift2(&frames[0], &frames[0].clone()), Shift::Same);
        let out = stitch(&frames).unwrap();
        assert_eq!(out.height(), 3000, "stitched height");
    }
    #[test]
    fn stitch_skips_fades_boxes_and_scrollbar() {
        // a bottom fade, a floating box that never moves, and a scroll bar handle that does
        let page = tall();
        let (vh, w) = (600u32, 320u32);
        let mut frames = Vec::new();
        let mut off = 0u32;
        let mut offs = Vec::new();
        loop {
            let mut f = RgbaImage::new(w, vh);
            for y in 0..vh { for x in 0..w {
                let mut p = if x < 300 { *page.get_pixel(x, off + y) } else { Px([240, 240, 240, 255]) };
                if x >= 306 && x < 314 { let ty = (off as f32 / 3000.0 * vh as f32) as u32; if y >= ty && y < ty + 60 { p = Px([120, 120, 120, 255]); } }
                if y >= vh - 50 { let k = (y - (vh - 50)) as f32 / 50.0 * 0.8; for c in 0..3 { p[c] = (p[c] as f32 * (1.0 - k) + 255.0 * k) as u8; } }
                if y >= vh - 120 && y < vh - 70 && x >= 30 && x < 270 { p = Px([30, 30, 200, 255]); }
                f.put_pixel(x, y, p);
            } }
            frames.push(f); offs.push(off);
            if off + vh >= 3000 { break; }
            off = (off + 280).min(3000 - vh);
        }
        let mut keep = vec![frames[0].clone()]; let mut moves = Vec::new();
        for i in 1..frames.len() {
            match find_shift2(&frames[i - 1], &frames[i]) { Shift::Moved { top, bot, s, .. } => { assert_eq!(s as u32, offs[i] - offs[i - 1], "frame {}", i); moves.push((top, bot, s)); keep.push(frames[i].clone()); } r => panic!("frame {}: {:?}", i, r) }
        }
        let out = stitch_moves(&keep, &moves).unwrap();
        assert_eq!(out.height(), 3000);
        // everything above the last screen is clean page: no box, no fade
        for y in (0..3000 - vh).step_by(7) { for x in [40u32, 150, 260] { assert_eq!(out.get_pixel(x, y), page.get_pixel(x, y), "at {} {}", x, y); } }
        // the scroll bar column is plain track
        for y in (0..3000).step_by(13) { assert_eq!(out.get_pixel(310, y), &Px([240, 240, 240, 255]), "bar at {}", y); }
    }
    /// LAKTA_PAGE=picture.png cargo test --release real_page -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_page() {
        let Ok(path) = std::env::var("LAKTA_PAGE") else { return };
        let page = image::open(path).unwrap().to_rgba8();
        let (pw, ph) = page.dimensions();
        let vh = 620u32; let step: u32 = std::env::var("LAKTA_STEP").ok().and_then(|v| v.parse().ok()).unwrap_or(300);
        let mut frames = Vec::new(); let mut off = 0u32; let mut seed = 1u32;
        loop {
            let mut f = RgbaImage::new(pw, vh);
            for y in 0..vh { for x in 0..pw {
                let mut p = *page.get_pixel(x, off + y);
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345); let n = ((seed >> 16) % 5) as i32 - 2;
                for c in 0..3 { p[c] = (p[c] as i32 + n).clamp(0, 255) as u8; }
                if y >= vh - 40 { let k = (y - (vh - 40)) as f32 / 40.0 * 0.85; for c in 0..3 { p[c] = (p[c] as f32 * (1.0 - k) + 255.0 * k) as u8; } }
                if y >= vh - 110 && y < vh - 60 && x >= 15 && x + 15 < pw { p = Px([250, 250, 250, 255]); if y == vh - 110 || y == vh - 61 { p = Px([200, 200, 200, 255]); } }
                f.put_pixel(x, y, p);
            } }
            frames.push(f);
            if off + vh >= ph { break; }
            off = (off + step).min(ph - vh);
        }
        let mut keep = vec![frames[0].clone()]; let mut moves = Vec::new();
        for i in 1..frames.len() { let r = find_shift2(keep.last().unwrap(), &frames[i]); eprintln!("{} {:?}", i, r); if let Shift::Moved { top, bot, s, .. } = r { moves.push((top, bot, s)); keep.push(frames[i].clone()); } }
        let out = stitch_moves(&keep, &moves).unwrap();
        out.save(std::env::temp_dir().join("real_out.png")).unwrap();
        let mut bad = 0;
        for y in 0..(ph - vh).min(out.height()) { let d: i32 = (20..pw - 30).map(|x| { let (a, b) = (out.get_pixel(x, y), page.get_pixel(x, y)); (a[0] as i32 - b[0] as i32).abs() }).max().unwrap(); if d > 12 { bad += 1; } }
        eprintln!("height {} of {}, rows that differ {}", out.height(), ph, bad);
    }
    #[test]
    fn rotate_and_trim() {
        let img = RgbaImage::from_pixel(200, 100, Px([10, 120, 200, 255]));
        let r = rotate_any(&img, 90.0, None, false);
        assert_eq!((r.width(), r.height()), (100, 200));
        let r = rotate_any(&img, 30.0, Some(Rgba([255, 255, 255, 255])), false);
        assert!(r.width() > 200 && r.height() > 100);
        assert_eq!(r.get_pixel(0, 0).0, [255, 255, 255, 255]);
        assert_eq!(r.get_pixel(r.width() / 2, r.height() / 2).0, [10, 120, 200, 255]);
        let c = rotate_any(&img, 10.0, None, true);
        // no empty corners left
        for p in [(0, 0), (c.width() - 1, 0), (0, c.height() - 1), (c.width() - 1, c.height() - 1)] { assert!(c.get_pixel(p.0, p.1)[3] > 200, "{:?}", p); }
        let mut b = RgbaImage::from_pixel(50, 40, Px([255, 255, 255, 255]));
        for y in 10..20 { for x in 5..30 { b.put_pixel(x, y, Px([0, 0, 0, 255])); } }
        let t = trim_bounds(&b, 10).unwrap();
        assert_eq!((t.min.x, t.min.y, t.max.x, t.max.y), (5.0, 10.0, 30.0, 20.0));
    }
    #[test]
    fn remove_two_colours() {
        let mut img = RgbaImage::from_pixel(10, 10, Px([255, 255, 255, 255]));
        img.put_pixel(1, 1, Px([255, 0, 0, 255])); img.put_pixel(2, 2, Px([0, 0, 255, 255])); img.put_pixel(9, 9, Px([255, 0, 0, 255]));
        let out = remove_colors(&img, Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(5.0, 5.0))), &[Rgba([255, 0, 0, 255]), Rgba([255, 255, 255, 255])], 5.0, 0.0);
        assert_eq!(out.get_pixel(1, 1)[3], 0); assert_eq!(out.get_pixel(0, 0)[3], 0);
        assert_eq!(out.get_pixel(2, 2)[3], 255); assert_eq!(out.get_pixel(9, 9)[3], 255);
    }
}
