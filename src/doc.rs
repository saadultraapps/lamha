//! An open image with its annotations and undo history.
use crate::obj::*;
use crate::{ops, render};
use eframe::egui::{Rect, Vec2};
use image::RgbaImage;
use std::path::PathBuf;
use std::sync::Arc;
use tiny_skia::Pixmap;

#[derive(Clone)]
struct Snapshot { base: BaseRef, objs: Vec<Obj>, next_num: u32 }

/// The image of an undo step: in memory, or written to a temporary file to keep memory free
#[derive(Clone)]
enum BaseRef { Mem(Arc<RgbaImage>), Disk(Arc<Spill>) }
/// An undo image in a temporary file. The file goes when the last undo step using it goes
/// (the image closes, or the step is dropped).
pub struct Spill { path: PathBuf, w: u32, h: u32, bytes: u64, mem: std::sync::Mutex<Option<Arc<RgbaImage>>> }
impl Drop for Spill { fn drop(&mut self) { let _ = std::fs::remove_file(&self.path); } }
/// Images smaller than this stay in memory: writing them out would save little
const SPILL_MIN_PIXELS: u64 = 1_000_000;
/// Undo files of one image take at most this much disk space; older steps go first
const UNDO_DISK_MAX: u64 = 3 * 1024 * 1024 * 1024;

/// %TEMP%\Lamha-undo\<process number>: this copy's undo files
pub fn undo_dir() -> PathBuf { std::env::temp_dir().join("Lamha-undo").join(std::process::id().to_string()) }
/// At start: remove undo files left by copies that are no longer running (after a crash)
pub fn undo_cleanup_old() {
    let root = std::env::temp_dir().join("Lamha-undo");
    let Ok(rd) = std::fs::read_dir(&root) else { return };
    for e in rd.flatten() {
        let pid: u32 = e.file_name().to_string_lossy().parse().unwrap_or(0);
        if pid != std::process::id() && !crate::platform::process_running(pid) { let _ = std::fs::remove_dir_all(e.path()); }
    }
}
/// At a normal close: remove this copy's undo files
pub fn undo_cleanup_own() { let _ = std::fs::remove_dir_all(undo_dir()); }

impl Spill {
    /// Write the image to a file on another thread; it stays in memory until the file is written
    fn start(img: Arc<RgbaImage>) -> Arc<Spill> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = undo_dir();
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(format!("{}.raw", N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
        let sp = Arc::new(Spill { path, w: img.width(), h: img.height(), bytes: img.as_raw().len() as u64, mem: std::sync::Mutex::new(Some(img)) });
        let s2 = sp.clone();
        let _ = std::thread::Builder::new().name("undo".into()).spawn(move || {
            let img = s2.mem.lock().ok().and_then(|g| g.clone());
            if let Some(img) = img {
                if std::fs::write(&s2.path, img.as_raw()).is_ok() {
                    // written: the memory copy can go (unless the file cannot be read back)
                    if std::fs::metadata(&s2.path).map(|m| m.len() == s2.bytes).unwrap_or(false) { if let Ok(mut g) = s2.mem.lock() { *g = None; } }
                }
            }
        });
        sp
    }
    fn load(&self) -> Option<Arc<RgbaImage>> {
        if let Some(a) = self.mem.lock().ok().and_then(|g| g.clone()) { return Some(a); }
        let data = std::fs::read(&self.path).ok()?;
        RgbaImage::from_raw(self.w, self.h, data).map(Arc::new)
    }
}
impl BaseRef {
    fn load(&self) -> Option<Arc<RgbaImage>> { match self { BaseRef::Mem(a) => Some(a.clone()), BaseRef::Disk(s) => s.load() } }
}

pub struct Document {
    pub name: String,
    pub source_path: Option<PathBuf>,
    pub saved_path: Option<PathBuf>,
    pub base: Arc<RgbaImage>,
    pub objs: Vec<Obj>,
    pub next_num: u32,
    pub dirty: bool,
    pub rev: u64,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// set when this picture is a page of an opened PDF
    pub pdf: Option<PdfOrigin>,
    /// the last change of the image itself when it touched only one area: (image before, image after, area),
    /// so the screen can redraw just that area
    pub base_edit: Option<(usize, usize, tiny_skia::IntRect)>,
}
/// Where a page came from, so the pages can be saved back as one PDF with their own paper size
#[derive(Clone, Debug)]
pub struct PdfOrigin { pub file: PathBuf, pub group: u64, pub page: usize, pub pt_w: f32, pub pt_h: f32 }

impl Document {
    pub fn new(img: RgbaImage, name: &str) -> Document {
        Document { name: name.to_string(), source_path: None, saved_path: None, base: Arc::new(img), objs: Vec::new(), next_num: 1, dirty: false, rev: 1, undo: Vec::new(), redo: Vec::new(), pdf: None, base_edit: None }
    }
    pub fn w(&self) -> u32 { self.base.width() }
    pub fn h(&self) -> u32 { self.base.height() }
    pub fn size(&self) -> Vec2 { Vec2::new(self.w() as f32, self.h() as f32) }
    /// The image as a drawable picture: made fresh each time, nothing is kept (it would be a second copy)
    pub fn base_pixmap(&self) -> Pixmap { render::image_to_pixmap(&self.base) }
    fn snap(&self) -> Snapshot { Snapshot { base: BaseRef::Mem(self.base.clone()), objs: self.objs.clone(), next_num: self.next_num } }
    /// Call before every change so it can be undone
    pub fn checkpoint(&mut self) {
        self.undo.push(self.snap());
        if self.undo.len() > 100 { self.undo.remove(0); }
        self.redo.clear();
    }
    /// Drop the last checkpoint (the change was cancelled)
    pub fn discard_checkpoint(&mut self) { self.undo.pop(); }
    pub fn touch(&mut self) { self.rev += 1; self.dirty = true; }
    fn apply(&mut self, s: Snapshot, base: Arc<RgbaImage>) {
        self.base = base; self.objs = s.objs; self.next_num = s.next_num; self.base_edit = None; self.touch();
        self.spill();
    }
    pub fn undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else { return false };
        // an image from a file that cannot be read any more: that step is lost
        let Some(b) = s.base.load() else { return false };
        let cur = self.snap(); self.redo.push(cur); self.apply(s, b); true
    }
    pub fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else { return false };
        let Some(b) = s.base.load() else { return false };
        let cur = self.snap(); self.undo.push(cur); self.apply(s, b); true
    }
    /// Undo images other than the one on screen go to temporary files instead of memory
    fn spill(&mut self) {
        let cur = Arc::as_ptr(&self.base) as usize;
        let mut made: std::collections::HashMap<usize, Arc<Spill>> = std::collections::HashMap::new();
        for s in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            let BaseRef::Mem(a) = &s.base else { continue };
            let key = Arc::as_ptr(a) as usize;
            if key == cur || (a.width() as u64 * a.height() as u64) < SPILL_MIN_PIXELS { continue; }
            let sp = made.entry(key).or_insert_with(|| Spill::start(a.clone())).clone();
            s.base = BaseRef::Disk(sp);
        }
        // keep the files of one image within bounds: the oldest steps go
        loop {
            let mut seen = std::collections::HashSet::new();
            let total: u64 = self.undo.iter().chain(self.redo.iter()).filter_map(|s| match &s.base { BaseRef::Disk(sp) if seen.insert(Arc::as_ptr(sp) as usize) => Some(sp.bytes), _ => None }).sum();
            if total <= UNDO_DISK_MAX || self.undo.len() <= 1 { break; }
            self.undo.remove(0);
        }
    }
    pub fn can_undo(&self) -> bool { !self.undo.is_empty() }
    pub fn can_redo(&self) -> bool { !self.redo.is_empty() }

    pub fn set_base(&mut self, img: RgbaImage) { self.base = Arc::new(img); self.base_edit = None; self.touch(); self.spill(); }
    /// The image changed only inside `r` (same size): the screen redraws just that area
    pub fn set_base_region(&mut self, img: RgbaImage, r: tiny_skia::IntRect) {
        let same_size = img.dimensions() == self.base.dimensions();
        let before = Arc::as_ptr(&self.base) as usize;
        self.base = Arc::new(img);
        self.base_edit = if same_size { Some((before, Arc::as_ptr(&self.base) as usize, r)) } else { None };
        self.touch();
        self.spill();
    }
    pub fn compose(&mut self, hide: Option<u64>, base_override: Option<&Pixmap>) -> Pixmap {
        let mut pm = match base_override { Some(b) => b.clone(), None => self.base_pixmap() };
        let visible: Vec<Obj> = self.objs.iter().filter(|o| Some(o.id) != hide).cloned().collect();
        render::draw_all(&mut pm, &visible);
        pm
    }
    pub fn flatten(&mut self) -> RgbaImage { render::pixmap_to_image(&self.compose(None, None)) }

    // ---------------------------------------------------------------- whole-document operations
    pub fn crop_to(&mut self, r: Rect) {
        self.checkpoint();
        let img = ops::crop(&self.base, r);
        for o in self.objs.iter_mut() { o.translate(-r.min.to_vec2()); }
        self.set_base(img);
    }
    pub fn resize_to(&mut self, w: u32, h: u32) {
        self.checkpoint();
        let (sx, sy) = (w as f32 / self.w() as f32, h as f32 / self.h() as f32);
        let img = ops::resize(&self.base, w, h);
        for o in self.objs.iter_mut() { o.scale(sx, sy); }
        self.set_base(img);
    }
    pub fn pad(&mut self, l: u32, t: u32, r: u32, b: u32, color: Option<Rgba>) {
        self.checkpoint();
        let img = ops::pad(&self.base, l, t, r, b, color);
        for o in self.objs.iter_mut() { o.translate(Vec2::new(l as f32, t as f32)); }
        self.set_base(img);
    }
    /// New canvas size; the picture goes at (x, y), which may be negative (cut off)
    pub fn canvas(&mut self, w: u32, h: u32, x: i64, y: i64, color: Option<Rgba>) {
        self.checkpoint();
        let mut out = RgbaImage::from_pixel(w, h, image::Rgba(color.map(|c| c.0).unwrap_or([0, 0, 0, 0])));
        image::imageops::overlay(&mut out, &*self.base, x, y);
        for o in self.objs.iter_mut() { o.translate(Vec2::new(x as f32, y as f32)); }
        self.set_base(out);
    }
    /// A bigger picture that holds the old one at (dx, dy), as made by a frame
    pub fn set_base_offset(&mut self, img: RgbaImage, dx: f32, dy: f32) {
        self.checkpoint();
        for o in self.objs.iter_mut() { o.translate(Vec2::new(dx, dy)); }
        self.set_base(img);
    }
    /// Replace everything by a flattened raster (rotate, flip, perspective)
    pub fn replace_flat(&mut self, img: RgbaImage) {
        self.checkpoint();
        self.objs.clear();
        self.set_base(img);
    }
}
