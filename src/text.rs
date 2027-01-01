//! Text shaping (Arabic joining + right-to-left) and glyph outlines for drawing on images.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use tiny_skia::{Path, PathBuilder, Transform};
use unicode_bidi::BidiInfo;

pub struct FontFile { pub data: Arc<Vec<u8>> }

/// (display name, regular file names, bold file names). Files are looked up in the system font folders.
const CANDIDATES: &[(&str, &[&str], &[&str])] = &[
    ("Segoe UI", &["segoeui.ttf"], &["segoeuib.ttf"]),
    ("Tahoma", &["tahoma.ttf"], &["tahomabd.ttf"]),
    ("Arial", &["arial.ttf"], &["arialbd.ttf"]),
    ("Sakkal Majalla", &["majalla.ttf"], &["majallab.ttf"]),
    ("Traditional Arabic", &["trado.ttf"], &["tradbdo.ttf"]),
    ("Simplified Arabic", &["simpo.ttf"], &["simpbdo.ttf"]),
    ("Arabic Typesetting", &["arabtype.ttf"], &[]),
    ("Times New Roman", &["times.ttf"], &["timesbd.ttf"]),
    ("Calibri", &["calibri.ttf"], &["calibrib.ttf"]),
    ("Consolas", &["consola.ttf"], &["consolab.ttf"]),
    ("Courier New", &["cour.ttf"], &["courbd.ttf"]),
    ("Impact", &["impact.ttf"], &[]),
    ("Comic Sans MS", &["comic.ttf"], &["comicbd.ttf"]),
    // Linux (used for testing)
    ("DejaVu Sans", &["DejaVuSans.ttf"], &["DejaVuSans-Bold.ttf"]),
];
const FALLBACKS: &[&str] = &["segoeui.ttf", "tahoma.ttf", "arial.ttf", "DejaVuSans.ttf"];

fn font_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(w) = std::env::var("WINDIR") { v.push(PathBuf::from(w).join("Fonts")); }
    v.push(PathBuf::from("C:\\Windows\\Fonts"));
    if let Ok(l) = std::env::var("LOCALAPPDATA") { v.push(PathBuf::from(l).join("Microsoft\\Windows\\Fonts")); }
    v.push(PathBuf::from("/usr/share/fonts/truetype/dejavu"));
    v
}
fn find_file(name: &str) -> Option<PathBuf> {
    for d in font_dirs() { let p = d.join(name); if p.exists() { return Some(p); } }
    None
}

#[derive(Default)]
struct Cache { files: HashMap<String, Option<Arc<FontFile>>> }
fn cache() -> &'static Mutex<Cache> { static C: OnceLock<Mutex<Cache>> = OnceLock::new(); C.get_or_init(|| Mutex::new(Cache::default())) }

fn load(file: &str) -> Option<Arc<FontFile>> {
    let mut c = cache().lock().unwrap();
    if let Some(f) = c.files.get(file) { return f.clone(); }
    let f = find_file(file).and_then(|p| std::fs::read(p).ok()).map(|d| Arc::new(FontFile { data: Arc::new(d) }));
    c.files.insert(file.to_string(), f.clone());
    f
}

/// Fonts that exist on this computer
pub fn available_fonts() -> Vec<String> {
    static L: OnceLock<Vec<String>> = OnceLock::new();
    L.get_or_init(|| CANDIDATES.iter().filter(|(_, r, _)| r.iter().any(|f| find_file(f).is_some())).map(|(n, _, _)| n.to_string()).collect()).clone()
}
pub fn default_font() -> String { available_fonts().first().cloned().unwrap_or_else(|| "Segoe UI".into()) }

fn faces_for(name: &str, bold: bool) -> Vec<Arc<FontFile>> {
    let mut out = Vec::new();
    if let Some((_, reg, b)) = CANDIDATES.iter().find(|(n, _, _)| *n == name) {
        if bold { for f in b.iter() { if let Some(x) = load(f) { out.push(x); break; } } }
        for f in reg.iter() { if let Some(x) = load(f) { out.push(x); break; } }
    }
    for f in FALLBACKS { if let Some(x) = load(f) { if !out.iter().any(|o| Arc::ptr_eq(&o.data, &x.data)) { out.push(x); } } }
    out
}

pub fn is_rtl(s: &str) -> bool {
    for c in s.chars() {
        let u = c as u32;
        if (0x0590..=0x08FF).contains(&u) || (0xFB1D..=0xFDFF).contains(&u) || (0xFE70..=0xFEFF).contains(&u) { return true; }
        if c.is_alphabetic() { return false; }
    }
    false
}

pub struct Layout { pub path: Option<Path>, pub width: f32, pub height: f32, pub line_height: f32 }

struct OutlineSink<'a> { pb: &'a mut PathBuilder, x: f32, y: f32, s: f32 }
impl ttf_parser::OutlineBuilder for OutlineSink<'_> {
    fn move_to(&mut self, x: f32, y: f32) { self.pb.move_to(self.x + x * self.s, self.y - y * self.s); }
    fn line_to(&mut self, x: f32, y: f32) { self.pb.line_to(self.x + x * self.s, self.y - y * self.s); }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) { self.pb.quad_to(self.x + x1 * self.s, self.y - y1 * self.s, self.x + x * self.s, self.y - y * self.s); }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.pb.cubic_to(self.x + x1 * self.s, self.y - y1 * self.s, self.x + x2 * self.s, self.y - y2 * self.s, self.x + x * self.s, self.y - y * self.s);
    }
    fn close(&mut self) { self.pb.close(); }
}

/// Lay out multi-line text. Origin is the top-left of the text block; each line is aligned
/// to the right when the paragraph is right-to-left.
pub fn layout(text: &str, font: &str, bold: bool, size: f32) -> Layout { layout_fx(text, font, bold, size, 0, 0.0, 1.0) }
/// `align`: 0 by direction, 1 left, 2 centre, 3 right; `letter`: extra space per letter as a share of the size; `line`: line height multiple
pub fn layout_fx(text: &str, font: &str, bold: bool, size: f32, align: u8, letter: f32, line: f32) -> Layout {
    let files = faces_for(font, bold);
    let faces: Vec<rustybuzz::Face> = files.iter().filter_map(|f| rustybuzz::Face::from_slice(&f.data, 0)).collect();
    if faces.is_empty() { return Layout { path: None, width: size, height: size, line_height: size }; }
    let main = &faces[0];
    let upem = main.units_per_em() as f32;
    let s = size / upem;
    let asc = main.ascender() as f32 * s;
    let desc = main.descender() as f32 * s;
    let line_h = (asc - desc + main.line_gap() as f32 * s).max(size * 1.1) * line.clamp(0.5, 4.0);
    let extra = letter * size;
    // joined Arabic letters must stay joined: there the space goes between words only
    let spaced = |rtl_run: bool, ch: Option<char>| if extra == 0.0 { 0.0 } else if !rtl_run || ch.map(|c| c.is_whitespace()).unwrap_or(false) { extra } else { 0.0 };
    let rtl = is_rtl(text);
    // shape all lines first to know the block width
    let mut lines: Vec<Vec<(usize, rustybuzz::GlyphBuffer, f32, bool, String)>> = Vec::new();
    let mut widths = Vec::new();
    for line in text.split('\n') {
        let mut runs = Vec::new();
        let mut w = 0.0;
        if !line.is_empty() {
            let info = BidiInfo::new(line, Some(if rtl { unicode_bidi::Level::rtl() } else { unicode_bidi::Level::ltr() }));
            let para = &info.paragraphs[0];
            let (levels, vruns) = info.visual_runs(para, para.range.clone());
            for r in vruns {
                let seg = &line[r.clone()];
                let lvl = levels[r.start];
                // pick the first face that has every character of this run
                let fi = faces.iter().position(|f| seg.chars().all(|c| c.is_whitespace() || c.is_control() || f.glyph_index(c).is_some())).unwrap_or(0);
                let face = &faces[fi];
                let mut buf = rustybuzz::UnicodeBuffer::new();
                buf.push_str(seg);
                buf.set_direction(if lvl.is_rtl() { rustybuzz::Direction::RightToLeft } else { rustybuzz::Direction::LeftToRight });
                let gb = rustybuzz::shape(face, &[], buf);
                let fs = size / face.units_per_em() as f32;
                let adv: f32 = gb.glyph_positions().iter().zip(gb.glyph_infos()).map(|(p, gi)| p.x_advance as f32 * fs + spaced(lvl.is_rtl(), seg.get(gi.cluster as usize..).and_then(|t| t.chars().next()))).sum();
                w += adv;
                runs.push((fi, gb, fs, lvl.is_rtl(), seg.to_string()));
            }
        }
        widths.push(w);
        lines.push(runs);
    }
    let block_w = widths.iter().cloned().fold(0.0, f32::max);
    let mut pb = PathBuilder::new();
    for (li, runs) in lines.iter().enumerate() {
        let base_y = li as f32 * line_h + asc + (line_h - (asc - desc)) / 2.0;
        let free = block_w - widths[li];
        let mut x = match align { 1 => 0.0, 2 => free / 2.0, 3 => free, _ => if rtl { free } else { 0.0 } };
        for (fi, gb, fs, run_rtl, seg) in runs {
            let face = &faces[*fi];
            for (gi, gp) in gb.glyph_infos().iter().zip(gb.glyph_positions()) {
                let gx = x + gp.x_offset as f32 * fs;
                let gy = base_y - gp.y_offset as f32 * fs;
                let mut sink = OutlineSink { pb: &mut pb, x: gx, y: gy, s: *fs };
                face.outline_glyph(ttf_parser::GlyphId(gi.glyph_id as u16), &mut sink);
                x += gp.x_advance as f32 * fs + spaced(*run_rtl, seg.get(gi.cluster as usize..).and_then(|t| t.chars().next()));
            }
        }
    }
    let n = text.split('\n').count().max(1);
    Layout { path: pb.finish(), width: block_w.max(size * 0.3), height: n as f32 * line_h, line_height: line_h }
}

/// Text path placed with its top-left at (x, y)
pub fn text_path(l: &Layout, x: f32, y: f32) -> Option<Path> {
    l.path.clone().and_then(|p| p.transform(Transform::from_translate(x, y)))
}
