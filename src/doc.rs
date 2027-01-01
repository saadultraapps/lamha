//! An open image with its annotations and undo history.
use crate::obj::*;
use crate::{ops, render};
use eframe::egui::{Rect, Vec2};
use image::RgbaImage;
use std::path::PathBuf;
use std::sync::Arc;
use tiny_skia::Pixmap;

#[derive(Clone)]
struct Snapshot { base: Arc<RgbaImage>, objs: Vec<Obj>, next_num: u32 }

pub struct Document {
    pub name: String,
    pub source_path: Option<PathBuf>,
    pub saved_path: Option<PathBuf>,
    pub base: Arc<RgbaImage>,
    base_pm: Option<Arc<Pixmap>>,
    pub objs: Vec<Obj>,
    pub next_num: u32,
    pub dirty: bool,
    pub rev: u64,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// set when this picture is a page of an opened PDF
    pub pdf: Option<PdfOrigin>,
    /// the last change of the image itself when it touched only one area: (picture before, picture after, area),
    /// so the screen can redraw just that area
    pub base_edit: Option<(usize, usize, tiny_skia::IntRect)>,
}
/// Where a page came from, so the pages can be saved back as one PDF with their own paper size
#[derive(Clone, Debug)]
pub struct PdfOrigin { pub file: PathBuf, pub group: u64, pub page: usize, pub pt_w: f32, pub pt_h: f32 }

impl Document {
    pub fn new(img: RgbaImage, name: &str) -> Document {
        Document { name: name.to_string(), source_path: None, saved_path: None, base: Arc::new(img), base_pm: None, objs: Vec::new(), next_num: 1, dirty: false, rev: 1, undo: Vec::new(), redo: Vec::new(), pdf: None, base_edit: None }
    }
    pub fn w(&self) -> u32 { self.base.width() }
    pub fn h(&self) -> u32 { self.base.height() }
    pub fn size(&self) -> Vec2 { Vec2::new(self.w() as f32, self.h() as f32) }
    pub fn base_pixmap(&mut self) -> Arc<Pixmap> {
        if self.base_pm.is_none() { self.base_pm = Some(Arc::new(render::image_to_pixmap(&self.base))); }
        self.base_pm.clone().unwrap()
    }
    /// the drawable picture, if it was made already
    pub fn base_pm_ready(&self) -> Option<Arc<Pixmap>> { self.base_pm.clone() }
    /// keep a drawable picture made elsewhere, when it is still of this image
    pub fn adopt_base_pm(&mut self, img: &Arc<RgbaImage>, pm: &Arc<Pixmap>) {
        if self.base_pm.is_none() && Arc::ptr_eq(img, &self.base) { self.base_pm = Some(pm.clone()); }
    }
    fn snap(&self) -> Snapshot { Snapshot { base: self.base.clone(), objs: self.objs.clone(), next_num: self.next_num } }
    /// Call before every change so it can be undone
    pub fn checkpoint(&mut self) {
        self.undo.push(self.snap());
        if self.undo.len() > 100 { self.undo.remove(0); }
        self.redo.clear();
    }
    /// Drop the last checkpoint (the change was cancelled)
    pub fn discard_checkpoint(&mut self) { self.undo.pop(); }
    pub fn touch(&mut self) { self.rev += 1; self.dirty = true; }
    fn apply(&mut self, s: Snapshot) {
        if !Arc::ptr_eq(&self.base, &s.base) { self.base_pm = None; }
        self.base = s.base; self.objs = s.objs; self.next_num = s.next_num; self.touch();
    }
    pub fn undo(&mut self) -> bool { if let Some(s) = self.undo.pop() { let cur = self.snap(); self.redo.push(cur); self.apply(s); true } else { false } }
    pub fn redo(&mut self) -> bool { if let Some(s) = self.redo.pop() { let cur = self.snap(); self.undo.push(cur); self.apply(s); true } else { false } }
    pub fn can_undo(&self) -> bool { !self.undo.is_empty() }
    pub fn can_redo(&self) -> bool { !self.redo.is_empty() }

    pub fn set_base(&mut self, img: RgbaImage) { self.base = Arc::new(img); self.base_pm = None; self.base_edit = None; self.touch(); }
    /// The image changed only inside `r` (same size): the drawable picture is patched there instead of made again
    pub fn set_base_region(&mut self, img: RgbaImage, r: tiny_skia::IntRect) {
        let same_size = img.dimensions() == self.base.dimensions();
        self.base = Arc::new(img);
        match (&self.base_pm, same_size) {
            (Some(old), true) => {
                let mut pm: Pixmap = (**old).clone();
                let part = image::imageops::crop_imm(&*self.base, r.x() as u32, r.y() as u32, r.width(), r.height()).to_image();
                let ppm = render::image_to_pixmap(&part);
                pm.draw_pixmap(r.x(), r.y(), ppm.as_ref(), &tiny_skia::PixmapPaint { blend_mode: tiny_skia::BlendMode::Source, ..Default::default() }, tiny_skia::Transform::identity(), None);
                let new = Arc::new(pm);
                self.base_edit = Some((Arc::as_ptr(old) as usize, Arc::as_ptr(&new) as usize, r));
                self.base_pm = Some(new);
            }
            _ => { self.base_pm = None; self.base_edit = None; }
        }
        self.touch();
    }
    pub fn compose(&mut self, hide: Option<u64>, base_override: Option<&Pixmap>) -> Pixmap {
        let b = self.base_pixmap();
        render::compose(&b, &self.objs, &render::RenderOpts { hide, base_override })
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
