//! The editor window.
use crate::config::Settings;
use crate::doc::Document;
use crate::obj::*;
use crate::platform::{self, CaptureKind, Incoming, Shared};
use crate::i18n::{self, tr};
use crate::{ops, render, text, ui};
use eframe::egui::{self, pos2, vec2, Align2, Color32, ColorImage, FontId, Key, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2};
use image::RgbaImage;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool { Select, Area, Arrow, Shape, Pen, Highlighter, Text, Stamp, Blur, Pixelate, Spotlight, Crop, Perspective, Rotate, Canvas, Eyedrop, RemoveColors, Pan }
const TOOLS: &[(Tool, &str, &str)] = &[
    (Tool::Select, "Select & move", "V"), (Tool::Area, "Select an area", "L"), (Tool::Pan, "Pan the view", "H"),
    (Tool::Arrow, "Arrow", "A"), (Tool::Shape, "Shapes", "R"), (Tool::Pen, "Pen", "P"), (Tool::Highlighter, "Highlighter", "M"),
    (Tool::Text, "Text", "T"), (Tool::Stamp, "Auto numbering", "N"),
    (Tool::Blur, "Blur", "B"), (Tool::Pixelate, "Pixelate", "X"), (Tool::Spotlight, "Spotlight", "S"),
    (Tool::Crop, "Crop", "C"), (Tool::Perspective, "Corner crop (scanner)", "K"), (Tool::Rotate, "Rotate the image", "O"), (Tool::Canvas, "Canvas size by hand", "G"),
    (Tool::Eyedrop, "Pick a colour", "I"), (Tool::RemoveColors, "Remove colours", "E"),
];

pub struct Style {
    pub color: Rgba, pub width: f32, pub dashed: bool, pub shadow: bool, pub opacity: f32,
    pub arrow: usize, pub shape: ShapeKind, pub fill: Option<Rgba>,
    pub text_size: f32, pub font: String, pub bold: bool, pub text_bg: Option<Rgba>, pub outline: bool,
    pub outline_color: Option<Rgba>, pub outline_w: f32, pub text_frame: Option<ShapeKind>, pub frame_color: Rgba, pub frame_w: f32, pub text_fx: TextFx,
    pub stamp_shape: StampShape, pub stamp_style: StampStyle, pub fmt: NumFmt, pub stamp_size: f32,
    pub blur: f32, pub pixel: f32, pub spot_dim: f32, pub spot_ellipse: bool, pub hl_color: Rgba, pub hl_width: f32, pub pen_width: f32,
}
impl Style {
    fn fit(&mut self, w: u32, h: u32) {
        let m = w.max(h) as f32;
        self.width = (m / 300.0).round().clamp(3.0, 14.0); self.pen_width = self.width;
        self.stamp_size = (m * 0.028).round().clamp(28.0, 110.0); self.text_size = (m * 0.022).round().clamp(18.0, 120.0);
        self.hl_width = (m / 70.0).round().clamp(14.0, 60.0); self.blur = (m / 160.0).round().clamp(5.0, 24.0); self.pixel = (m / 110.0).round().clamp(6.0, 40.0);
    }
}

struct DocView { doc: Document, zoom: f32, pan: Vec2, fit_pending: bool }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Handle { A, B, Ctrl, Corner(u8), Size, Quad(u8), Rot, ImgCorner(u8) }

enum Drag {
    New { start: Pos2, id: u64 },
    Move { last: Pos2, moved: bool },
    Handle { h: Handle, moved: bool, orig: Obj },
    CropNew { start: Pos2 },
    CropHandle { h: Handle },
    CropMove { last: Pos2 },
    AreaNew { start: Pos2 },
    RotDrag { a0: f32, base: f32 },
    CanvHandle { h: Handle },
    CanvMove { last: Pos2 },
    AreaHandle { h: Handle },
    Region { start: Pos2 },
    Stamp { start: Pos2 },
    Pan { last: Pos2 },
}

#[derive(Default)]
struct ColorRm { region: Option<Rect>, colors: Vec<Rgba>, tol: f32, soft: f32, key: u64, preview: Option<Arc<RgbaImage>>, active: bool }

#[derive(PartialEq)]
enum Dialog { None, Update, Print, Help, Resize, Canvas, Colors, Pending, Border, Watermark, Caption, Merge, Settings, SaveAll, CloseTab(usize), Quit, AfterSave { path: PathBuf, count: usize } }

pub struct LamhaApp {
    shared: Arc<Shared>,
    docs: Vec<DocView>,
    active: usize,
    tool: Tool,
    st: Style,
    sel: Option<u64>,
    drag: Option<Drag>,
    editing: Option<u64>,
    next_id: u64,
    /// the picture on screen in tiles: a tile's texture is made when it first comes into view
    tiles: Vec<(Option<TextureHandle>, Rect)>,
    tex_key: (usize, u64, u64),
    /// the finished picture on screen, what it was drawn from, and how it is shown
    drawn: Option<crate::view::Drawn>,
    /// the picture is shown halved this many times (large pictures seen zoomed out)
    view_k: u32,
    /// each tile's place in the shown (maybe halved) picture, in pixels
    tile_px: Vec<tiny_skia::IntRect>,
    /// a full redraw running on another thread, for the state `key`
    job: Option<((usize, u64, u64), std::sync::mpsc::Receiver<crate::view::Drawn>)>,
    tiles_dirty: bool,
    /// while one object is dragged: (object, document change when the drag began) and its own small texture
    live: Option<(u64, u64)>,
    /// the moving object's own picture: texture, where it goes, how far it had been moved when it was drawn, whole (not cut at the image edge)
    live_tex: Option<(TextureHandle, Rect, Vec2, bool)>,
    /// how far the moving object was dragged since it started moving
    live_shift: Vec2,
    /// the first file tab shown when not all fit
    tab_first: usize,
    /// files waiting for a choice before they open, and that choice
    pending: std::collections::VecDeque<Pending>,
    pend_pick: u8, pend_one: usize, pend_text: String,
    /// about how big the picture would be saved: (what it was worked out for, bytes), the one being worked out, and when the picture last changed
    size_est: Option<(SizeKey, u64)>,
    size_job: Option<(SizeKey, std::sync::mpsc::Receiver<Option<u64>>)>,
    size_seen: (SizeKey, Instant),
    print: Option<PrintUi>,
    help_topic: usize,
    /// the Esc that opened a dialog must not also close it in the same frame
    esc_pass: u64,
    help_find: String,
    print_last: crate::print::PrintSettings,
    crop: Option<Rect>,
    /// cropping a picture placed on top instead of the whole image
    crop_obj: Option<u64>,
    area: Option<Rect>,
    rot_deg: f32,
    rot_crop: bool,
    canv: Option<Rect>,
    area_clear: bool,
    ctrl_down: bool,
    quad: Option<[Pos2; 4]>,
    crm: ColorRm,
    /// the colours window: which look, how strong, and its preview (key, picture)
    cm_mode: usize, cm_amount: f32, cm_preview: Option<(u64, Arc<RgbaImage>)>,
    dialog: Dialog,
    toast: Option<(String, Instant)>,
    icons: HashMap<String, TextureHandle>,
    clipboard: Option<arboard::Clipboard>,
    last_style_ckpt: Option<(u64, Instant)>,
    space_pan: bool,
    hover_doc: Option<Pos2>,
    dark: bool,
    // dialog fields
    d_w: u32, d_h: u32, d_keep: bool, d_pct: f32,
    d_pad: [u32; 4], d_pad_each: bool, d_pad_color: Option<Rgba>, cv_mode: u8, cv_w: u32, cv_h: u32, cv_anchor: u8, cv_unit: u8, cv_dpi: f32,
    bd_w: f32, bd_color: Rgba, bd_radius: f32, bd_shadow: bool,
    wm_kind: u8, wm_text: String, wm_size: f32, wm_color: Rgba, wm_opacity: f32, wm_pos: u8, wm_angle: f32, wm_img: Option<Arc<RgbaImage>>,
    cp_text: String, cp_below: bool, cp_size: f32, cp_color: Rgba, cp_bg: Rgba, cp_align: u8,
    m_sel: Vec<bool>, m_dir: ops::MergeDir, m_cols: usize, m_gap: u32, m_pad: u32, m_bg: Option<Rgba>, m_equal: bool,
    s_edit: Settings, s_msg: String, rec_hk: Option<usize>,
    sa_format: String, sa_dir: String, sa_one_pdf: bool,
    started_hidden: bool,
    first_frame: bool,
    geom: crate::config::WinGeom,
    geom_saved: (crate::config::WinGeom, Instant),
    rclick: Option<(Instant, Pos2)>,
    rmenu: Option<Pos2>,
    last_title: String,
    first_frame_logged: bool,
    set_tab: u8,
}

fn rgba_c32(c: Rgba) -> Color32 { Color32::from_rgba_unmultiplied(c.0[0], c.0[1], c.0[2], c.0[3]) }
fn c32_rgba(c: Color32) -> Rgba { let [r, g, b, a] = c.to_srgba_unmultiplied(); Rgba([r, g, b, a]) }
const PALETTE: [[u8; 3]; 12] = [[255, 59, 48], [255, 149, 0], [255, 204, 0], [52, 199, 89], [0, 183, 255], [0, 122, 255], [175, 82, 222], [255, 45, 146], [255, 255, 255], [142, 142, 147], [60, 60, 67], [0, 0, 0]];
const HL_PALETTE: [[u8; 3]; 6] = [[255, 235, 59], [166, 255, 77], [77, 255, 234], [255, 122, 230], [255, 183, 77], [124, 183, 255]];

impl LamhaApp {
    pub fn new(cc: &eframe::CreationContext, shared: Arc<Shared>, hidden: bool) -> LamhaApp {
        use raw_window_handle::HasWindowHandle;
        Self::create(&cc.egui_ctx, cc.window_handle().ok().map(|h| h.as_raw()), shared, hidden)
    }
    /// Set up the editor for a window, whichever way it is drawn
    pub fn create(ctx: &egui::Context, handle: Option<raw_window_handle::RawWindowHandle>, shared: Arc<Shared>, hidden: bool) -> LamhaApp {
        let _ = shared.ctx.set(ctx.clone());
        #[cfg(windows)]
        if let Some(raw_window_handle::RawWindowHandle::Win32(w)) = handle { shared.editor_hwnd.store(w.hwnd.get(), std::sync::atomic::Ordering::SeqCst); }
        let _ = handle;
        let s = shared.settings.lock().unwrap().clone();
        ui::setup_fonts(ctx);
        ui::apply_theme(ctx, &s.theme);
        let mut app = LamhaApp {
            shared, docs: Vec::new(), active: 0, tool: Tool::Select,
            st: Style {
                color: Rgba::RED, width: 5.0, dashed: false, shadow: true, opacity: 1.0, arrow: 0, shape: ShapeKind::Rect, fill: None,
                text_size: 32.0, font: text::default_font(), bold: true, text_bg: None, outline: false, outline_color: None, outline_w: 0.12, text_frame: None, frame_color: Rgba::BLACK, frame_w: 3.0, text_fx: TextFx::default(),
                stamp_shape: StampShape::Circle, stamp_style: StampStyle::Solid, fmt: NumFmt::Digits, stamp_size: 44.0,
                blur: 10.0, pixel: 12.0, spot_dim: 0.6, spot_ellipse: false, hl_color: Rgba([255, 235, 59, 255]), hl_width: 22.0, pen_width: 5.0,
            },
            sel: None, drag: None, editing: None, next_id: 1, tiles: Vec::new(), tex_key: (usize::MAX, 0, 0), drawn: None, view_k: 0, tile_px: Vec::new(), job: None, tiles_dirty: false, live: None, live_tex: None, live_shift: Vec2::ZERO, tab_first: 0, pending: Default::default(), pend_pick: 0, pend_one: 1, pend_text: String::new(), size_est: None, size_job: None, size_seen: (SizeKey::default(), Instant::now()), print: None, print_last: Default::default(), help_topic: 0, help_find: String::new(), esc_pass: u64::MAX,
            crop: None, crop_obj: None, area: None, area_clear: false, rot_deg: 0.0, rot_crop: false, canv: None, ctrl_down: false, quad: None, crm: ColorRm { tol: 12.0, soft: 8.0, ..Default::default() }, cm_mode: 0, cm_amount: 100.0, cm_preview: None, dialog: Dialog::None, toast: None,
            icons: HashMap::new(), clipboard: arboard::Clipboard::new().ok(), last_style_ckpt: None, space_pan: false, hover_doc: None, dark: false,
            d_w: 0, d_h: 0, d_keep: true, d_pct: 100.0, d_pad: [40; 4], d_pad_each: false, d_pad_color: Some(Rgba::WHITE), cv_mode: 0, cv_w: 0, cv_h: 0, cv_anchor: 4, cv_unit: 0, cv_dpi: 96.0,
            bd_w: 12.0, bd_color: Rgba::WHITE, bd_radius: 0.0, bd_shadow: false,
            wm_kind: 0, wm_text: String::new(), wm_size: 5.0, wm_color: Rgba::WHITE, wm_opacity: 0.45, wm_pos: 4, wm_angle: -30.0, wm_img: None,
            cp_text: String::new(), cp_below: true, cp_size: 4.0, cp_color: Rgba([30, 30, 34, 255]), cp_bg: Rgba::WHITE, cp_align: 1,
            m_sel: Vec::new(), m_dir: ops::MergeDir::Horizontal, m_cols: 2, m_gap: 20, m_pad: 0, m_bg: Some(Rgba::WHITE), m_equal: true,
            s_edit: s.clone(), s_msg: String::new(), rec_hk: None, sa_format: s.format.clone(), sa_dir: s.save_dir.clone(), sa_one_pdf: false,
            started_hidden: hidden, first_frame: true, geom: crate::config::WinGeom::load(), geom_saved: (crate::config::WinGeom::load(), Instant::now()), rclick: None, rmenu: None, last_title: String::new(), first_frame_logged: false, set_tab: 0,
        };
        app.make_icons(ctx);
        app
    }
    fn pal(&self) -> ui::Pal { ui::pal(self.dark) }

    // ------------------------------------------------------------------ icons
    fn make_icons(&mut self, ctx: &egui::Context) {
        let mk = |ctx: &egui::Context, name: &str, pm: &Pixmap| ctx.load_texture(name, ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data()), TextureOptions::LINEAR);
        for dark in [false, true] {
            let sfx = if dark { "_d" } else { "_l" };
            let p = ui::pal(dark);
            let fgc = p.text.to_array();
            let fg = Rgba([fgc[0], fgc[1], fgc[2], 255]);
            let blue = Rgba([61, 109, 242, 255]);
            let ob = |kind: Kind, color: Rgba, width: f32| Obj { id: 0, kind, color, width, dashed: false, shadow: false, opacity: 1.0, rot: 0.0 };
            let draw = |pm: &mut Pixmap, o: Obj| { let mut s = false; render::draw_object(pm, &o, 64.0, 64.0, &mut s, &[]); };
            let mut put = |name: String, f: &dyn Fn(&mut Pixmap)| { let mut pm = Pixmap::new(64, 64).unwrap(); f(&mut pm); let t = mk(ctx, &name, &pm); self.icons.insert(name, t); };
            for (i, (_, st)) in ARROW_PRESETS.iter().enumerate() {
                let (a, b) = (pos2(10.0, 52.0), pos2(54.0, 12.0));
                let ctrl = if st.body == Body::Curved { pos2(8.0, 8.0) } else { a.lerp(b, 0.5) };
                put(format!("arrow{}{}", i, sfx), &|pm| draw(pm, ob(Kind::Arrow { a, b, ctrl, style: *st }, fg, 4.5)));
            }
            for (i, (_, sk)) in SHAPES.iter().enumerate() {
                put(format!("shape{}{}", i, sfx), &|pm| draw(pm, ob(Kind::Shape { rect: Rect::from_min_max(pos2(9.0, 9.0), pos2(55.0, 55.0)), shape: *sk, fill: None }, fg, 3.5)));
            }
            for (i, (_, ss)) in STAMP_SHAPES.iter().enumerate() {
                put(format!("stamp{}{}", i, sfx), &|pm| draw(pm, ob(Kind::Stamp { c: pos2(32.0, 30.0), num: 1, fmt: NumFmt::Digits, shape: *ss, style: StampStyle::Solid, size: 34.0 }, blue, 3.0)));
            }
            let w = fg;
            let tool_icon = |pm: &mut Pixmap, t: Tool| {
                match t {
                    Tool::Select => { let mut pb = tiny_skia::PathBuilder::new(); pb.move_to(20.0, 10.0); pb.line_to(46.0, 34.0); pb.line_to(34.0, 36.0); pb.line_to(41.0, 52.0); pb.line_to(35.0, 55.0); pb.line_to(28.0, 39.0); pb.line_to(20.0, 47.0); pb.close();
                        let mut p = tiny_skia::Paint::default(); p.set_color_rgba8(w.0[0], w.0[1], w.0[2], 255); p.anti_alias = true; pm.fill_path(&pb.finish().unwrap(), &p, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None); }
                    Tool::Area => { let mut o = ob(Kind::Shape { rect: Rect::from_min_max(pos2(8.0, 10.0), pos2(56.0, 50.0)), shape: ShapeKind::Rect, fill: None }, w, 4.0); o.dashed = true; draw(pm, o); draw(pm, ob(Kind::Shape { rect: Rect::from_min_max(pos2(38.0, 38.0), pos2(58.0, 58.0)), shape: ShapeKind::Cross, fill: Some(Rgba([61, 139, 255, 255])) }, w, 0.0)); }
                    Tool::Rotate => { let st = ARROW_PRESETS.iter().find(|(n, _)| *n == "Curved").map(|(_, s)| *s).unwrap_or(ARROW_PRESETS[0].1); draw(pm, ob(Kind::Arrow { a: pos2(12.0, 44.0), b: pos2(50.0, 18.0), ctrl: pos2(10.0, 8.0), style: st }, w, 4.5)); draw(pm, ob(Kind::Shape { rect: Rect::from_min_max(pos2(30.0, 34.0), pos2(56.0, 58.0)), shape: ShapeKind::Rect, fill: None }, w, 3.5)); }
                    Tool::Canvas => { let mut o = ob(Kind::Shape { rect: Rect::from_min_max(pos2(6.0, 6.0), pos2(58.0, 58.0)), shape: ShapeKind::Rect, fill: None }, w, 3.0); o.dashed = true; draw(pm, o); draw(pm, ob(Kind::Shape { rect: Rect::from_min_max(pos2(18.0, 18.0), pos2(46.0, 46.0)), shape: ShapeKind::Rect, fill: Some(w.with_alpha(0.35)) }, w, 3.5)); }
                    Tool::Pan => draw(pm, ob(Kind::Shape { rect: Rect::from_min_max(pos2(12.0, 12.0), pos2(52.0, 52.0)), shape: ShapeKind::Cross, fill: Some(w) }, w, 0.0)),
                    Tool::Arrow => draw(pm, ob(Kind::Arrow { a: pos2(10.0, 54.0), b: pos2(54.0, 10.0), ctrl: pos2(32.0, 32.0), style: ARROW_PRESETS[0].1 }, w, 5.0)),
                    Tool::Shape => { draw(pm, ob(Kind::Shape { rect: Rect::from_min_max(pos2(8.0, 8.0), pos2(40.0, 40.0)), shape: ShapeKind::Rect, fill: None }, w, 4.0)); draw(pm, ob(Kind::Shape { rect: Rect::from_min_max(pos2(26.0, 26.0), pos2(57.0, 57.0)), shape: ShapeKind::Ellipse, fill: None }, w, 4.0)); }
                    Tool::Pen => draw(pm, ob(Kind::Pen { pts: (0..20).map(|i| pos2(10.0 + i as f32 * 2.3, 40.0 + (i as f32 * 0.6).sin() * 12.0)).collect(), highlighter: false }, w, 4.0)),
                    Tool::Highlighter => { draw(pm, ob(Kind::Pen { pts: vec![pos2(10.0, 36.0), pos2(54.0, 36.0)], highlighter: true }, Rgba([255, 214, 0, 255]), 18.0)); draw(pm, ob(Kind::Shape { rect: Rect::from_min_max(pos2(12.0, 30.0), pos2(52.0, 31.0)), shape: ShapeKind::Rect, fill: Some(w) }, w, 2.0)); }
                    Tool::Text => draw(pm, ob(Kind::Text { pos: pos2(18.0, 6.0), text: "T".into(), style: TextStyle::plain(44.0, text::default_font(), true, None, false) }, w, 1.0)),
                    Tool::Stamp => draw(pm, ob(Kind::Stamp { c: pos2(32.0, 32.0), num: 1, fmt: NumFmt::Digits, shape: StampShape::Circle, style: StampStyle::Solid, size: 42.0 }, blue, 3.0)),
                    Tool::Blur => { for i in 0..4 { draw(pm, ob(Kind::Shape { rect: Rect::from_center_size(pos2(32.0, 32.0), Vec2::splat(46.0 - i as f32 * 11.0)), shape: ShapeKind::Ellipse, fill: Some(w.with_alpha(0.25)) }, w, 0.0)); } }
                    Tool::Pixelate => { for y in 0..4 { for x in 0..4 { let a = if (x + y) % 2 == 0 { 0.9 } else { 0.35 }; draw(pm, ob(Kind::Shape { rect: Rect::from_min_size(pos2(12.0 + x as f32 * 10.0, 12.0 + y as f32 * 10.0), Vec2::splat(10.0)), shape: ShapeKind::Rect, fill: Some(w.with_alpha(a)) }, w, 0.0)); } } }
                    Tool::Spotlight => { draw(pm, ob(Kind::Shape { rect: Rect::from_min_max(pos2(6.0, 6.0), pos2(58.0, 58.0)), shape: ShapeKind::Frame, fill: Some(w.with_alpha(0.35)) }, w, 0.0)); draw(pm, ob(Kind::Shape { rect: Rect::from_min_max(pos2(20.0, 20.0), pos2(44.0, 44.0)), shape: ShapeKind::Star, fill: Some(Rgba([255, 190, 0, 255])) }, w, 0.0)); }
                    Tool::Crop => { draw(pm, ob(Kind::Shape { rect: Rect::from_min_max(pos2(16.0, 6.0), pos2(48.0, 48.0)), shape: ShapeKind::Bracket, fill: None }, w, 5.0)); draw(pm, ob(Kind::Arrow { a: pos2(8.0, 16.0), b: pos2(56.0, 16.0), ctrl: pos2(32.0, 16.0), style: ARROW_PRESETS[13].1 }, w, 5.0)); draw(pm, ob(Kind::Arrow { a: pos2(48.0, 16.0), b: pos2(48.0, 58.0), ctrl: pos2(48.0, 30.0), style: ARROW_PRESETS[13].1 }, w, 5.0)); }
                    Tool::Perspective => { draw(pm, ob(Kind::Shape { rect: Rect::from_min_max(pos2(10.0, 12.0), pos2(54.0, 52.0)), shape: ShapeKind::Trapezoid, fill: None }, w, 3.5)); for p in [pos2(19.0, 12.0), pos2(45.0, 12.0), pos2(54.0, 52.0), pos2(10.0, 52.0)] { draw(pm, ob(Kind::Shape { rect: Rect::from_center_size(p, Vec2::splat(9.0)), shape: ShapeKind::Ellipse, fill: Some(Rgba([61, 139, 255, 255])) }, w, 2.0)); } }
                    Tool::Eyedrop => { draw(pm, ob(Kind::Arrow { a: pos2(12.0, 52.0), b: pos2(44.0, 20.0), ctrl: pos2(30.0, 30.0), style: ARROW_PRESETS[13].1 }, w, 6.0)); draw(pm, ob(Kind::Shape { rect: Rect::from_center_size(pos2(46.0, 18.0), Vec2::splat(18.0)), shape: ShapeKind::Ellipse, fill: Some(w) }, w, 0.0)); }
                    Tool::RemoveColors => { for (i, c) in [[255u8, 59, 48], [52, 199, 89], [0, 122, 255]].iter().enumerate() { draw(pm, ob(Kind::Shape { rect: Rect::from_min_size(pos2(8.0 + i as f32 * 16.0, 14.0 + i as f32 * 6.0), Vec2::new(18.0, 30.0)), shape: ShapeKind::RoundRect, fill: Some(Rgba([c[0], c[1], c[2], 255])) }, w, 0.0)); } draw(pm, ob(Kind::Arrow { a: pos2(8.0, 56.0), b: pos2(56.0, 8.0), ctrl: pos2(32.0, 32.0), style: ARROW_PRESETS[13].1 }, w, 5.0)); }
                }
            };
            for (t, _, _) in TOOLS { put(format!("tool{:?}{}", t, sfx), &|pm| tool_icon(pm, *t)); }
            for (name, _, _) in ui::ICONS {
                if let Some(pm) = ui::draw_icon(name, fgc) { let t = mk(ctx, &format!("i_{}{}", name, sfx), &pm); self.icons.insert(format!("i_{}{}", name, sfx), t); }
            }
        }
        for (name, _, _) in ui::ICONS { if let Some(pm) = ui::draw_icon(name, [255, 255, 255, 255]) { let t = mk(ctx, &format!("i_{}_w", name), &pm); self.icons.insert(format!("i_{}_w", name), t); } }
    }
    fn icon(&self, k: &str, s: f32) -> egui::Image<'static> {
        let key = format!("{}{}", k, if self.dark { "_d" } else { "_l" });
        let t = self.icons.get(&key).or_else(|| self.icons.get(k)).expect("icon");
        egui::Image::from_texture(egui::load::SizedTexture::new(t.id(), vec2(s, s)))
    }
    fn icon_white(&self, k: &str, s: f32) -> egui::Image<'static> {
        let t = &self.icons[&format!("{}_w", k)];
        egui::Image::from_texture(egui::load::SizedTexture::new(t.id(), vec2(s, s)))
    }

    // ------------------------------------------------------------------ documents
    fn cur(&mut self) -> Option<&mut DocView> { self.docs.get_mut(self.active) }
    fn add_doc(&mut self, img: RgbaImage, name: &str, path: Option<PathBuf>) {
        self.finish_text();
        self.st.fit(img.width(), img.height());
        let mut d = Document::new(img, name);
        d.source_path = path;
        self.docs.push(DocView { doc: d, zoom: 1.0, pan: Vec2::ZERO, fit_pending: true });
        self.active = self.docs.len() - 1;
        self.sel = None; self.crop = None; self.quad = None; self.crm = ColorRm { tol: self.crm.tol, soft: self.crm.soft, ..Default::default() };
        if matches!(self.tool, Tool::Crop | Tool::Perspective | Tool::RemoveColors | Tool::Rotate | Tool::Canvas) { self.tool = Tool::Select; }
    }
    pub fn open_path(&mut self, p: &Path) {
        crate::crashlog::doing(&format!("opening {}", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
        if crate::pdf_read::is_pdf(p) {
            match crate::pdf_read::page_sizes(p) {
                Ok(sizes) if sizes.len() == 1 => self.open_pdf_pages(p, &[0]),
                Ok(sizes) => { self.pending.push_back(Pending::Pdf { path: p.to_path_buf(), sizes }); }
                Err(e) => self.say(i18n::trf("Could not open {}: {}", &[&p.display(), &e])),
            }
            return;
        }
        // a very large picture: ask first, before it is read
        let bytes = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        if let Ok((w, h)) = image::image_dimensions(p) {
            if w as u64 * h as u64 > BIG_PIXELS || bytes > BIG_BYTES { self.pending.push_back(Pending::Big { path: p.to_path_buf(), w, h, bytes }); return; }
        }
        self.open_image(p, None);
    }
    /// Read a picture, as it is or shrunk to `fit` pixels
    fn open_image(&mut self, p: &Path, fit: Option<(u32, u32)>) {
        match image::open(p) {
            Ok(i) => {
                let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Image".into());
                // into_rgba8 takes the pixels over when they already are RGBA, with no second copy
                let img = match fit { Some((w, h)) => { let big = i.into_rgba8(); image::imageops::thumbnail(&big, w, h) } None => i.into_rgba8() };
                let smaller = fit.is_some();
                self.add_doc(img, &name, Some(p.to_path_buf()));
                // the smaller copy never overwrites the original by a plain Save
                if smaller { if let Some(d) = self.cur() { d.doc.source_path = None; d.doc.name = format!("{}_smaller", name); } }
            }
            Err(e) => self.say(i18n::trf("Could not open {}: {}", &[&p.display(), &e])),
        }
    }
    /// Chosen pages of a PDF open as images; saving one of them saves them all back into one PDF
    fn open_pdf_pages(&mut self, p: &Path, pages: &[usize]) {
        match crate::pdf_read::read_pages(p, pages) {
            Ok(list) => {
                let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "PDF".into());
                let group = self.new_id();
                let n = list.len();
                let first = self.docs.len();
                let many = pages.len() > 1 || crate::pdf_read::page_sizes(p).map(|s| s.len() > 1).unwrap_or(false);
                for (i, pg) in list {
                    let name = if many { format!("{} p{}", stem, i + 1) } else { stem.clone() };
                    self.add_doc(pg.img, &name, Some(p.to_path_buf()));
                    if let Some(d) = self.cur() { d.doc.pdf = Some(crate::doc::PdfOrigin { file: p.to_path_buf(), group, page: i, pt_w: pg.pt_w, pt_h: pg.pt_h }); }
                }
                // show the first page
                if n > 0 { self.active = first; }
                if n > 1 { self.say(i18n::trf("Opened {} pages. Saving any page saves them all as one PDF.", &[&n])); }
            }
            Err(e) => self.say(i18n::trf("Could not open {}: {}", &[&p.display(), &e])),
        }
    }
    /// The window for the first file waiting for a choice
    fn pending_dialog(&mut self, ctx: &egui::Context, enter: bool, close: &mut bool) {
        let p = self.pal();
        let Some(item) = self.pending.front().cloned() else { *close = true; return };
        // anchored by its top, so it does not jump while its contents change
        let top = (ctx.content_rect().height() * 0.22).max(40.0);
        let win = |t: &str| egui::Window::new(egui::RichText::new(t).font(ui::bold(15.5))).collapsible(false).resizable(false).pivot(Align2::CENTER_TOP).default_pos(ui::spot(ctx, Align2::CENTER_TOP, [0.0, top])).constrain(true).min_width(420.0).max_width(460.0);
        let free = crate::crashlog::free_mb();
        let mb = |v: u64| if v >= 1024 { format!("{:.1} GB", v as f64 / 1024.0) } else { format!("{} MB", v) };
        let mut act: Option<u8> = None; // 1 open, 2 skip
        match &item {
            Pending::Big { path, w, h, bytes } => {
                let (w, h, bytes) = (*w, *h, *bytes);
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let px = w as f64 * h as f64;
                // the picture, its drawable copy and the copy on screen
                let need = (px * 12.0 / 1_048_576.0) as u64;
                let k = (SMALL_COPY_PIXELS / px).sqrt().min(1.0);
                let (sw, sh) = (((w as f64) * k).round().max(1.0) as u32, ((h as f64) * k).round().max(1.0) as u32);
                win(tr("Large picture")).show(ctx, |ui| ui::column(ui, |ui| {
                    ui.label(egui::RichText::new(i18n::vis(&name)).strong());
                    let file = if bytes >= 1_048_576 { mb(bytes / 1_048_576) } else { format!("{} KB", (bytes / 1024).max(1)) };
                    ui.label(i18n::trf("{} × {} pixels ({} million), file {}", &[&w, &h, &format!("{:.0}", px / 1e6), &file]));
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(i18n::trf("Editing it needs about {} of memory, and Lamha may become slow.", &[&mb(need)])).color(Color32::from_rgb(230, 150, 30)));
                    if let Some(f) = free { if need > f * 8 / 10 { ui.label(egui::RichText::new(i18n::trf("This PC has about {} of memory free now, so it may not fit.", &[&mb(f)])).color(p.danger)); } }
                    ui.add_space(6.0);
                    ui::seg(ui, &mut self.pend_pick, &[(0u8, tr("Open a smaller copy")), (1u8, tr("Open as it is"))]);
                    ui.label(egui::RichText::new(if self.pend_pick == 0 { i18n::trf("The copy is {} × {} pixels. The original file is not changed.", &[&sw, &sh]) } else { tr("Full size, best for small details.").into() }).color(p.text2));
                    ui.add_space(8.0);
                    ui::row(ui, |ui| {
                        if ui::primary_key(ui, tr("Open"), &p, enter, true) { act = Some(1); }
                        if ui::cancel_key(ui, tr("Don't open")).clicked() { act = Some(2); }
                    });
                }));
                if act == Some(1) {
                    let path = path.clone();
                    let fit = if self.pend_pick == 0 { Some((sw, sh)) } else { None };
                    self.pending.pop_front();
                    crate::crashlog::doing(&format!("opening a large picture {}x{}", w, h));
                    self.open_image(&path, fit);
                }
            }
            Pending::Pdf { path, sizes } => {
                let total = sizes.len();
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let mut chosen: Option<Vec<usize>> = None;
                let mut bad = false;
                let mut enter_box = false;
                win(tr("Open PDF")).show(ctx, |ui| ui::column(ui, |ui| {
                    ui.label(egui::RichText::new(i18n::vis(&name)).strong());
                    ui.label(i18n::trf("{} pages", &[&total]));
                    ui.add_space(4.0);
                    ui::seg(ui, &mut self.pend_pick, &[(0u8, tr("All pages")), (1u8, tr("One page")), (2u8, tr("Some pages"))]);
                    ui.add_space(4.0);
                    match self.pend_pick {
                        1 => {
                            ui::row(ui, |ui| { ui.label(tr("Page")); ui::stepper(ui, &mut self.pend_one, 1..=total, 1); ui.label(i18n::trf("of {}", &[&total])); });
                            chosen = Some(vec![self.pend_one.clamp(1, total) - 1]);
                        }
                        2 => {
                            ui.label(tr("Pages, for example 1-3, 5, 8"));
                            let r = ui.add(egui::TextEdit::singleline(&mut self.pend_text).desired_width(260.0).hint_text("1-3, 5"));
                            if self.pend_text.is_empty() && !r.has_focus() && !r.lost_focus() { r.request_focus(); }
                            // Enter in the box opens the pages
                            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) { enter_box = true; }
                            chosen = crate::pdf_read::parse_pages(&self.pend_text, total);
                            if chosen.is_none() && !self.pend_text.trim().is_empty() { bad = true; ui.label(egui::RichText::new(i18n::trf("Use page numbers from 1 to {}, with commas and dashes.", &[&total])).color(p.danger)); }
                        }
                        _ => chosen = Some((0..total).collect()),
                    }
                    let n = chosen.as_ref().map(|c| c.len()).unwrap_or(0);
                    let need = chosen.as_ref().map(|c| crate::pdf_read::memory_mb(sizes, c)).unwrap_or(0);
                    let too_many = n > crate::pdf_read::MAX_PAGES || need > crate::pdf_read::MAX_MB || free.map(|f| need > f * 8 / 10).unwrap_or(false);
                    if n > 0 {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(if n == 1 { i18n::trf("1 page, about {} of memory", &[&mb(need)]) } else { i18n::trf("{} pages, about {} of memory", &[&n, &mb(need)]) }).color(p.text2));
                        if too_many {
                            ui.label(egui::RichText::new(i18n::trf("That is more than Lamha can open at once ({} pages at most, and the memory this PC has free). Choose fewer pages, then open the rest later.", &[&crate::pdf_read::MAX_PAGES])).color(p.danger));
                        } else if n > crate::pdf_read::EASY_PAGES || need > crate::pdf_read::EASY_MB {
                            ui.label(egui::RichText::new(tr("This many pages may make Lamha slow. Opening fewer pages at a time is smoother.")).color(Color32::from_rgb(230, 150, 30)));
                        }
                    }
                    if n > 0 && n < total { ui::para(ui, "Saving makes a new PDF with only the opened pages (name_edited.pdf). The original file is not changed.", p.text2); }
                    ui.add_space(8.0);
                    let ok = n > 0 && !too_many && !bad;
                    ui::row(ui, |ui| {
                        if ui::primary_key(ui, tr("Open"), &p, enter || (enter_box && ok), ok) { act = Some(1); }
                        if ui::cancel_key(ui, tr("Don't open")).clicked() { act = Some(2); }
                    });
                }));
                if act == Some(1) {
                    if let Some(c) = chosen {
                        let path = path.clone();
                        self.pending.pop_front();
                        crate::crashlog::doing(&format!("opening {} PDF pages", c.len()));
                        self.open_pdf_pages(&path, &c);
                    }
                }
            }
        }
        if act == Some(2) { self.pending.pop_front(); }
        if act.is_some() { self.pend_pick = 0; self.pend_one = 1; self.pend_text.clear(); if self.pending.is_empty() { *close = true; } }
    }
    /// Save all open pages of the PDF that this image came from, in page order, with their own paper sizes
    fn save_pdf_group(&mut self, group: u64, path: &Path) -> Result<usize, String> {
        let mut idx: Vec<usize> = (0..self.docs.len()).filter(|&i| self.docs[i].doc.pdf.as_ref().map(|o| o.group) == Some(group)).collect();
        idx.sort_by_key(|&i| self.docs[i].doc.pdf.as_ref().map(|o| o.page).unwrap_or(0));
        let ex = self.shared.settings.lock().unwrap().export();
        let imgs: Vec<(RgbaImage, f32, f32)> = idx.iter().map(|&i| { let d = &mut self.docs[i].doc; let o = d.pdf.clone().unwrap(); (ex.fit(&d.flatten()).into_owned(), o.pt_w, o.pt_h) }).collect();
        let sized: Vec<(&RgbaImage, f32, f32)> = imgs.iter().map(|(i, w, h)| (i, *w, *h)).collect();
        crate::pdf::write_pdf_sized_q(path, &sized, ex.pdf_q).map_err(|e| e.to_string())?;
        for &i in &idx { let d = &mut self.docs[i].doc; d.saved_path = Some(path.to_path_buf()); d.dirty = false; }
        Ok(idx.len())
    }
    fn say(&mut self, t: String) { self.toast = Some((t, Instant::now())); }
    fn new_id(&mut self) -> u64 { self.next_id += 1; self.next_id }
    fn obj_mut(&mut self, id: u64) -> Option<&mut Obj> { self.docs.get_mut(self.active).and_then(|d| d.doc.objs.iter_mut().find(|o| o.id == id)) }
    fn obj(&self, id: u64) -> Option<&Obj> { self.docs.get(self.active).and_then(|d| d.doc.objs.iter().find(|o| o.id == id)) }

    fn finish_text(&mut self) {
        if let Some(id) = self.editing.take() {
            if let Some(dv) = self.docs.get_mut(self.active) {
                let empty = dv.doc.objs.iter().any(|o| o.id == id && matches!(&o.kind, Kind::Text { text, .. } if text.trim().is_empty()));
                if empty { dv.doc.objs.retain(|o| o.id != id); dv.doc.discard_checkpoint(); if self.sel == Some(id) { self.sel = None; } }
                dv.doc.touch();
            }
        }
    }

    // ------------------------------------------------------------------ clipboard & files
    fn copy_image(&mut self) {
        let Some(dv) = self.docs.get_mut(self.active) else { return };
        let img = dv.doc.flatten();
        let data = arboard::ImageData { width: img.width() as usize, height: img.height() as usize, bytes: std::borrow::Cow::Owned(img.into_raw()) };
        if self.clipboard.is_none() { self.clipboard = arboard::Clipboard::new().ok(); }
        match self.clipboard.as_mut().map(|c| c.set_image(data)) {
            Some(Ok(())) => self.say(tr("Image copied to the clipboard").into()),
            Some(Err(e)) => self.say(i18n::trf("Copy failed: {}", &[&e])),
            None => self.say(tr("Clipboard is not available").into()),
        }
    }
    fn paste(&mut self) {
        if self.clipboard.is_none() { self.clipboard = arboard::Clipboard::new().ok(); }
        let Some(cb) = self.clipboard.as_mut() else { return };
        let mut got: Option<RgbaImage> = None;
        if let Ok(img) = cb.get_image() { got = RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned()); }
        if got.is_none() {
            // copied image files from Explorer, or a path as text
            let mut paths: Vec<PathBuf> = cb.get().file_list().unwrap_or_default();
            if paths.is_empty() { if let Ok(t) = cb.get_text() { let p = PathBuf::from(t.trim().trim_matches('"')); if p.exists() { paths.push(p); } } }
            let imgs: Vec<PathBuf> = paths.into_iter().filter(|p| is_image(p)).collect();
            if !imgs.is_empty() {
                if self.docs.is_empty() || imgs.len() > 1 { for p in imgs { self.open_path(&p); } return; }
                got = image::open(&imgs[0]).ok().map(|i| i.to_rgba8());
            }
        }
        let Some(img) = got else { self.say(tr("There is no image in the clipboard").into()); return };
        // fully transparent alpha from some apps: treat as opaque
        let img = fix_alpha(img);
        if self.docs.is_empty() { self.add_doc(img, "Pasted", None); return; }
        let id = self.new_id();
        let st_shadow = self.st.shadow;
        let dv = &mut self.docs[self.active];
        let (dw, dh) = (dv.doc.w() as f32, dv.doc.h() as f32);
        let k = (dw * 0.7 / img.width() as f32).min(dh * 0.7 / img.height() as f32).min(1.0);
        let size = vec2(img.width() as f32 * k, img.height() as f32 * k);
        let rect = Rect::from_center_size(pos2(dw / 2.0, dh / 2.0), size);
        dv.doc.checkpoint();
        dv.doc.objs.push(Obj { id, kind: Kind::Image { img: Arc::new(img), rect, quad: None }, color: Rgba::BLACK, width: 0.0, dashed: false, shadow: st_shadow, opacity: 1.0, rot: 0.0 });
        dv.doc.touch();
        self.sel = Some(id); self.tool = Tool::Select;
    }
    fn open_dialog(&mut self) {
        if let Some(files) = rfd::FileDialog::new().add_filter(tr("Images and PDF"), &["png", "jpg", "jpeg", "bmp", "gif", "webp", "tif", "tiff", "pdf"]).add_filter("PDF", &["pdf"]).pick_files() {
            for f in files { self.open_path(&f); }
        }
    }
    fn insert_image_dialog(&mut self) {
        if let Some(f) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "bmp", "gif", "webp"]).pick_file() {
            if let Ok(i) = image::open(&f) {
                if self.docs.is_empty() { self.open_path(&f); return; }
                let img = i.to_rgba8(); let id = self.new_id();
                let dv = &mut self.docs[self.active];
                let (dw, dh) = (dv.doc.w() as f32, dv.doc.h() as f32);
                let k = (dw * 0.6 / img.width() as f32).min(dh * 0.6 / img.height() as f32).min(1.0);
                let rect = Rect::from_center_size(pos2(dw / 2.0, dh / 2.0), vec2(img.width() as f32 * k, img.height() as f32 * k));
                dv.doc.checkpoint();
                dv.doc.objs.push(Obj { id, kind: Kind::Image { img: Arc::new(img), rect, quad: None }, color: Rgba::BLACK, width: 0.0, dashed: false, shadow: false, opacity: 1.0, rot: 0.0 });
                dv.doc.touch(); self.sel = Some(id); self.tool = Tool::Select;
            }
        }
    }

    fn save(&mut self, save_as: bool) {
        self.finish_text();
        let s = self.shared.settings.lock().unwrap().clone();
        let Some(dv) = self.docs.get_mut(self.active) else { return };
        let path = if save_as {
            let mut d = rfd::FileDialog::new().set_directory(&s.save_dir).set_file_name(format!("{}.{}", dv.doc.name, if dv.doc.pdf.is_some() { "pdf" } else { s.format.as_str() }))
                .add_filter("PNG", &["png"]).add_filter("JPEG", &["jpg", "jpeg"]).add_filter("PDF", &["pdf"]).add_filter("BMP", &["bmp"]).add_filter("WebP", &["webp"]);
            if let Some(p) = &dv.doc.saved_path { if let Some(par) = p.parent() { d = d.set_directory(par); } }
            match d.save_file() { Some(p) => p, None => return }
        } else if let Some(p) = &dv.doc.saved_path { p.clone() } else if dv.doc.pdf.is_some() {
            PathBuf::from("page.pdf")
        } else {
            let name = if dv.doc.source_path.is_some() { format!("{}_edited", dv.doc.name) } else { dv.doc.name.clone() };
            unique_path(Path::new(&s.save_dir), &name, &s.format)
        };
        // a page of an opened PDF saved as PDF: all its pages go back into one file
        if let (Some(o), true) = (dv.doc.pdf.clone(), crate::pdf_read::is_pdf(&path)) {
            let path = if !save_as && dv.doc.saved_path.is_none() {
                let stem = o.file.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                unique_path(o.file.parent().unwrap_or(Path::new(&s.save_dir)), &format!("{}_edited", stem), "pdf")
            } else { path };
            match self.save_pdf_group(o.group, &path) {
                Ok(n) => { crate::config::recent_add(&path); self.after_save(path, n.max(1)); }
                Err(e) => self.say(i18n::trf("Could not save: {}", &[&e])),
            }
            return;
        }
        let img = dv.doc.flatten();
        match save_image(&img, &path, &s.export()) {
            Ok(()) => {
                dv.doc.saved_path = Some(path.clone()); dv.doc.dirty = false;
                crate::config::recent_add(&path);
                dv.doc.name = path.file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                self.after_save(path, 1);
            }
            Err(e) => self.say(i18n::trf("Could not save: {}", &[&e])),
        }
    }
    fn save_all(&mut self) {
        self.finish_text();
        let fmt = self.sa_format.clone(); let dir = PathBuf::from(&self.sa_dir); let ex = self.shared.settings.lock().unwrap().export();
        let _ = std::fs::create_dir_all(&dir);
        if fmt == "pdf" && self.sa_one_pdf {
            let imgs: Vec<(RgbaImage, f32, f32)> = self.docs.iter_mut().map(|d| { let i = ex.fit(&d.doc.flatten()).into_owned(); let (w, h) = d.doc.pdf.as_ref().map(|o| (o.pt_w, o.pt_h)).unwrap_or((i.width() as f32 * 0.75, i.height() as f32 * 0.75)); (i, w, h) }).collect();
            let refs: Vec<(&RgbaImage, f32, f32)> = imgs.iter().map(|(i, w, h)| (i, *w, *h)).collect();
            let p = unique_path(&dir, &format!("Lamha_{}", platform::stamp()), "pdf");
            match crate::pdf::write_pdf_sized_q(&p, &refs, ex.pdf_q) {
                Ok(()) => { for d in self.docs.iter_mut() { d.doc.dirty = false; } crate::config::recent_add(&p); let n = refs.len(); self.after_save(p, n.max(2)); }
                Err(e) => self.say(i18n::trf("Could not save: {}", &[&e])),
            }
            return;
        }
        let mut n = 0; let mut fails = 0; let mut err = String::new(); let mut last = None;
        for d in self.docs.iter_mut() {
            let p = unique_path(&dir, &d.doc.name, &fmt);
            let img = d.doc.flatten();
            match save_image(&img, &p, &ex) { Ok(()) => { n += 1; d.doc.dirty = false; crate::config::recent_add(&p); d.doc.saved_path = Some(p.clone()); last = Some(p); } Err(e) => { fails += 1; err = e; } }
        }
        if fails > 0 { self.say(i18n::trf("Saved {} images, {} failed: {}", &[&n, &fails, &err])); }
        else if let Some(p) = last { self.after_save(p, n.max(2)); }
    }
    /// one question after saving one image, or a whole set
    fn after_save(&mut self, path: PathBuf, count: usize) {
        if self.shared.settings.lock().unwrap().ask_after_save { self.dialog = Dialog::AfterSave { path, count }; }
        else if count > 1 { self.say(i18n::trf("{} images saved", &[&count])); } else { self.say(format!("{}: {}", tr("Saved"), path.display())); }
    }

    // ------------------------------------------------------------------ style application
    fn apply_style_to_sel(&mut self, f: impl Fn(&mut Obj, &Style)) {
        let Some(id) = self.sel else { return };
        let need_ckpt = !matches!(self.last_style_ckpt, Some((i, t)) if i == id && t.elapsed() < Duration::from_millis(1500));
        let st = self.st_clone();
        if let Some(dv) = self.docs.get_mut(self.active) {
            if need_ckpt { dv.doc.checkpoint(); }
            if let Some(o) = dv.doc.objs.iter_mut().find(|o| o.id == id) { f(o, &st); }
            dv.doc.touch();
        }
        self.last_style_ckpt = Some((id, Instant::now()));
    }
    fn st_clone(&self) -> Style {
        let s = &self.st;
        Style { color: s.color, width: s.width, dashed: s.dashed, shadow: s.shadow, opacity: s.opacity, arrow: s.arrow, shape: s.shape, fill: s.fill,
            text_size: s.text_size, font: s.font.clone(), bold: s.bold, text_bg: s.text_bg, outline: s.outline, outline_color: s.outline_color, outline_w: s.outline_w, text_frame: s.text_frame, frame_color: s.frame_color, frame_w: s.frame_w, text_fx: s.text_fx, stamp_shape: s.stamp_shape, stamp_style: s.stamp_style,
            fmt: s.fmt, stamp_size: s.stamp_size, blur: s.blur, pixel: s.pixel, spot_dim: s.spot_dim, spot_ellipse: s.spot_ellipse, hl_color: s.hl_color, hl_width: s.hl_width, pen_width: s.pen_width }
    }
    /// Load the selected object's look into the panel
    fn load_style_from_sel(&mut self) {
        let Some(o) = self.sel.and_then(|id| self.obj(id)).cloned() else { return };
        match &o.kind {
            Kind::Pen { highlighter: true, .. } => { self.st.hl_color = o.color; self.st.hl_width = o.width; }
            Kind::Pen { .. } => { self.st.color = o.color; self.st.pen_width = o.width; }
            Kind::Arrow { style, .. } => { self.st.color = o.color; self.st.width = o.width; if let Some(i) = ARROW_PRESETS.iter().position(|(_, s)| s == style) { self.st.arrow = i; } }
            Kind::Shape { shape, fill, .. } => { self.st.color = o.color; self.st.width = o.width; self.st.shape = *shape; self.st.fill = *fill; }
            Kind::Text { style, .. } => { self.st.color = o.color; self.st.text_size = style.size; self.st.font = style.font.clone(); self.st.bold = style.bold; self.st.text_bg = style.bg; self.st.outline = style.outline; self.st.outline_color = style.outline_color; self.st.outline_w = style.outline_w; self.st.text_frame = style.frame; self.st.frame_color = style.frame_color; self.st.frame_w = style.frame_w; self.st.text_fx = style.fx; }
            Kind::Stamp { shape, style, fmt, size, .. } => { self.st.color = o.color; self.st.stamp_shape = *shape; self.st.stamp_style = *style; self.st.fmt = *fmt; self.st.stamp_size = *size; }
            Kind::Blur { strength, pixelate, .. } => { if *pixelate { self.st.pixel = *strength } else { self.st.blur = *strength } }
            Kind::Spotlight { dim, ellipse, .. } => { self.st.spot_dim = *dim; self.st.spot_ellipse = *ellipse; }
            Kind::Image { .. } => {}
        }
        self.st.dashed = o.dashed; self.st.shadow = o.shadow; self.st.opacity = o.opacity;
    }

    fn renumber(&mut self) {
        let Some(dv) = self.docs.get_mut(self.active) else { return };
        dv.doc.checkpoint();
        let mut n = 0;
        for o in dv.doc.objs.iter_mut() { if let Kind::Stamp { num, .. } = &mut o.kind { n += 1; *num = n; } }
        dv.doc.next_num = n + 1; dv.doc.touch();
    }
    fn delete_sel(&mut self) {
        let Some(id) = self.sel.take() else { return };
        if self.editing == Some(id) { self.editing = None; }
        if let Some(dv) = self.docs.get_mut(self.active) { dv.doc.checkpoint(); dv.doc.objs.retain(|o| o.id != id); dv.doc.touch(); }
    }
    fn duplicate_sel(&mut self) {
        let Some(id) = self.sel else { return };
        let nid = self.new_id();
        if let Some(dv) = self.docs.get_mut(self.active) {
            if let Some(o) = dv.doc.objs.iter().find(|o| o.id == id).cloned() {
                dv.doc.checkpoint();
                let mut c = o; c.id = nid; c.translate(vec2(20.0, 20.0));
                if let Kind::Stamp { num, .. } = &mut c.kind { *num = dv.doc.next_num; dv.doc.next_num += 1; }
                dv.doc.objs.push(c); dv.doc.touch(); self.sel = Some(nid);
            }
        }
    }
    fn reorder_sel(&mut self, to_front: bool) {
        let Some(id) = self.sel else { return };
        if let Some(dv) = self.docs.get_mut(self.active) {
            if let Some(i) = dv.doc.objs.iter().position(|o| o.id == id) {
                dv.doc.checkpoint();
                let o = dv.doc.objs.remove(i);
                if to_front { dv.doc.objs.push(o) } else { dv.doc.objs.insert(0, o) }
                dv.doc.touch();
            }
        }
    }

    fn set_tool(&mut self, t: Tool) {
        self.finish_text();
        if t == self.tool { return; }
        // switching tools cancels whatever the old tool had on screen; nothing is applied
        self.crop = None; self.crop_obj = None; self.area = None; self.rot_deg = 0.0; self.canv = None; self.quad = None;
        if t != Tool::RemoveColors { self.crm.active = false; self.crm.preview = None; }
        self.tool = t;
        if t != Tool::Select { self.sel = None; }
        if let Some(dv) = self.docs.get_mut(self.active) {
            match t {
                Tool::Crop => self.crop = Some(Rect::from_min_size(Pos2::ZERO, dv.doc.size())),
                Tool::Canvas => { self.canv = Some(Rect::from_min_size(Pos2::ZERO, dv.doc.size())); dv.zoom *= 0.8; }
                Tool::Perspective => {
                    let flat = dv.doc.flatten();
                    let (w, h) = (flat.width() as f32, flat.height() as f32);
                    self.quad = Some(ops::detect_quad(&flat).unwrap_or([pos2(w * 0.08, h * 0.08), pos2(w * 0.92, h * 0.08), pos2(w * 0.92, h * 0.92), pos2(w * 0.08, h * 0.92)]));
                }
                Tool::RemoveColors => { self.crm.active = true; self.crm.colors.clear(); self.crm.region = None; self.crm.key = 0; }
                _ => {}
            }
        }
    }

    // ------------------------------------------------------------------ capture
    fn capture(&mut self, k: CaptureKind, delay: u32) { self.finish_text(); platform::request_capture(&self.shared, k, delay); }

    fn drain_incoming(&mut self) {
        let items: Vec<Incoming> = std::mem::take(&mut *self.shared.queue.lock().unwrap());
        for i in items {
            if i.img.width() == 0 { if let Some(p) = &i.path { self.open_path(p); } continue; }
            if i.autosaved { self.add_doc(i.img, &i.name, None); if let Some(d) = self.cur() { d.doc.saved_path = i.path; } }
            else { self.add_doc(i.img, &i.name, i.path); }
        }
        let t: Vec<String> = std::mem::take(&mut *self.shared.toasts.lock().unwrap());
        if let Some(last) = t.into_iter().last() { self.say(last); }
    }
}

pub fn is_image(p: &Path) -> bool {
    matches!(p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref(), Some("png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "tif" | "tiff"))
}
fn fix_alpha(mut img: RgbaImage) -> RgbaImage {
    if img.pixels().all(|p| p[3] == 0) { for p in img.pixels_mut() { p[3] = 255; } }
    img
}
pub fn unique_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let _ = std::fs::create_dir_all(dir);
    let clean: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let clean = if clean.trim().is_empty() { "Image".to_string() } else { clean };
    let mut p = dir.join(format!("{}.{}", clean, ext));
    let mut i = 2;
    while p.exists() { p = dir.join(format!("{}_{}.{}", clean, i, ext)); i += 1; }
    p
}
pub fn save_image(img: &RgbaImage, path: &Path, ex: &crate::config::Export) -> Result<(), String> {
    if let Some(d) = path.parent() { let _ = std::fs::create_dir_all(d); }
    let img = ex.fit(img);
    let img: &RgbaImage = &img;
    let jpg_q = ex.jpg_q;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "png".into());
    let on_white = || {
        let mut rgb = image::RgbImage::new(img.width(), img.height());
        for (o, p) in rgb.pixels_mut().zip(img.pixels()) { let a = p[3] as u32; for c in 0..3 { o[c] = ((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8; } }
        rgb
    };
    match ext.as_str() {
        "pdf" => crate::pdf::write_pdf_q(path, &[img], ex.pdf_q).map_err(|e| e.to_string()),
        "jpg" | "jpeg" => {
            let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(f), jpg_q);
            enc.encode_image(&on_white()).map_err(|e| e.to_string())
        }
        "bmp" => on_white().save(path).map_err(|e| e.to_string()),
        "png" if ex.png_small => {
            use image::ImageEncoder;
            let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
            let enc = image::codecs::png::PngEncoder::new_with_quality(std::io::BufWriter::new(f), image::codecs::png::CompressionType::Best, image::codecs::png::FilterType::Adaptive);
            enc.write_image(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8).map_err(|e| e.to_string())
        }
        _ => img.save(path).map_err(|e| e.to_string()),
    }
}

// ====================================================================== drawing the UI
impl eframe::App for LamhaApp {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] { visuals.panel_fill.to_normalized_gamma_f32() }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) { self.exit(); }
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) { self.frame(ctx); }
}

impl LamhaApp {
    pub fn exit(&mut self) { self.geom.save(); }
    /// One frame of the editor
    pub fn frame(&mut self, ctx: &egui::Context) {
        crate::crashlog::FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if crate::crashlog::WANT_CAUSES.swap(false, std::sync::atomic::Ordering::Relaxed) {
            let c: Vec<String> = ctx.repaint_causes().iter().map(|c| format!("{}", c)).collect();
            if let Ok(mut g) = crate::crashlog::CAUSES.lock() { *g = c.join("; "); }
        }
        // Next to the clock nothing is seen: if Windows keeps asking this hidden window to draw, it waits a
        // little each time instead of taking a whole processor core
        if platform::editor_hidden(&self.shared) { std::thread::sleep(Duration::from_millis(50)); }
        if !self.first_frame_logged { self.first_frame_logged = true; crate::log("first frame drawn"); }
        self.dark = ctx.theme() == egui::Theme::Dark;
        if self.first_frame {
            self.first_frame = false;
            if self.started_hidden { platform::hide_editor(&self.shared); }
        }
        if self.shared.open_settings.swap(false, std::sync::atomic::Ordering::SeqCst) { self.open_settings(); }
        if self.shared.update_prompt.swap(false, std::sync::atomic::Ordering::SeqCst) && self.dialog == Dialog::None { self.dialog = Dialog::Update; }
        self.track_window(ctx);
        self.drain_incoming();
        if self.dialog == Dialog::None && !self.pending.is_empty() { self.dialog = Dialog::Pending; }
        // keep the note of what is open up to date, for the problem log
        {
            let mut st = crate::crashlog::State { images: self.docs.len(), ..Default::default() };
            for d in &self.docs { let (w, h) = (d.doc.w(), d.doc.h()); st.pixels += w as u64 * h as u64; if w as u64 * h as u64 > st.biggest.0 as u64 * st.biggest.1 as u64 { st.biggest = (w, h); } }
            crate::crashlog::set_state(st);
        }
        // dropped files
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        for p in dropped { if is_image(&p) || crate::pdf_read::is_pdf(&p) { self.open_path(&p); } }
        // closing: keep running in the tray
        if ctx.input(|i| i.viewport().close_requested()) && !self.shared.quit.load(std::sync::atomic::Ordering::SeqCst) {
            let tray = cfg!(windows) && self.shared.settings.lock().unwrap().close_to_tray;
            let unsaved = self.docs.iter().any(|d| d.doc.dirty);
            if tray { ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose); self.geom.save(); platform::hide_editor(&self.shared); }
            else if unsaved && self.dialog != Dialog::Quit { ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose); self.dialog = Dialog::Quit; }
        }
        if self.shared.exit_req.swap(false, std::sync::atomic::Ordering::SeqCst) {
            self.finish_text();
            if self.docs.iter().any(|d| d.doc.dirty) { self.dialog = Dialog::Quit; } else { self.shared.quit.store(true, std::sync::atomic::Ordering::SeqCst); }
        }
        if self.shared.quit.load(std::sync::atomic::Ordering::SeqCst) { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }

        let p = self.pal();
        self.handle_keys(ctx);
        self.top_bar(ctx);
        self.tabs_bar(ctx);
        self.status_bar(ctx);
        let side = |id: &'static str, start: bool| -> egui::SidePanel {
            // the tool rail sits on the reading side: left in English, right in Arabic
            if start != i18n::rtl() { egui::SidePanel::left(id) } else { egui::SidePanel::right(id) }
        };
        let frame = egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(6, 8)).stroke(Stroke::new(1.0_f32, p.border));
        let (layout, icon, hidden, top) = { let s = self.shared.settings.lock().unwrap(); (s.tb_layout.min(3), s.tb_icon.clamp(14, 40) as f32, s.tb_hidden.clone(), s.tb_top.clone()) };
        let shown: Vec<Tool> = TOOLS.iter().map(|(t, _, _)| *t).filter(|t| !hidden.contains(&format!("{:?}", t))).collect();
        let (side_tools, top_tools): (Vec<Tool>, Vec<Tool>) = match layout {
            2 => (Vec::new(), shown),
            3 => shown.into_iter().partition(|t| !top.contains(&format!("{:?}", t))),
            _ => (shown, Vec::new()),
        };
        let bw = icon + 20.0;
        if !top_tools.is_empty() {
            let f = egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(8, 4)).stroke(Stroke::new(1.0_f32, p.border));
            egui::TopBottomPanel::top("toolsbar").frame(f).show(ctx, |ui| { if self.dialog != Dialog::None { ui.disable(); } self.tool_strip(ui, &top_tools, false, 1, icon) });
        }
        if !side_tools.is_empty() {
            let cols = if layout == 1 { 2 } else { 1 };
            side("tools", true).exact_width(bw * cols as f32 + 2.0 * (cols as f32 - 1.0) + 14.0).resizable(false).frame(frame).show(ctx, |ui| { if self.dialog != Dialog::None { ui.disable(); } self.tool_strip(ui, &side_tools, true, cols, icon) });
        }
        let frame2 = egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(14, 10)).stroke(Stroke::new(1.0_f32, p.border));
        let props_w = (ctx.content_rect().width() * 0.24).clamp(210.0, 300.0);
        side("props", false).exact_width(props_w).resizable(false).frame(frame2).show(ctx, |ui| {
            if self.dialog != Dialog::None { ui.disable(); } 
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| { let w = ui.available_width() - 10.0; ui.set_max_width(w); ui::column(ui, |ui| { ui.set_max_width(w); self.props_panel(ui) }); });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.canvas)).show(ctx, |ui| {
            
            if self.docs.is_empty() { self.welcome(ui); } else { self.canvas(ui, ctx); }
        });
        self.tools_menu(ctx);
        // while a window or message is open, the editor behind it is dimmed and takes no clicks, wheel or keys
        if self.dialog != Dialog::None {
            let screen = ctx.content_rect();
            egui::Area::new(egui::Id::new("modal_block")).order(egui::Order::Background).fixed_pos(screen.min).constrain(false).interactable(true).show(ctx, |ui| {
                ui.set_clip_rect(screen);
                let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
                // the colours window shows its preview on the image itself, so the image stays bright
                if self.dialog != Dialog::Colors { ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(if self.dark { 90 } else { 60 })); }
            });
        }
        self.dialogs(ctx);
        if let Some((t, at)) = &self.toast {
            if at.elapsed() < Duration::from_millis(3800) {
                let t = t.clone();
                egui::Area::new(egui::Id::new("toast")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -46.0)).show(ctx, |ui| {
                    egui::Frame::new().fill(if self.dark { Color32::from_rgb(58, 62, 70) } else { Color32::from_rgb(40, 44, 52) }).corner_radius(8).inner_margin(egui::Margin::symmetric(16, 10))
                        .show(ui, |ui| { ui.label(egui::RichText::new(t).size(14.5).color(Color32::WHITE)); });
                });
                ctx.request_repaint_after(Duration::from_millis(300));
            } else { self.toast = None; }
        }
        let title = match self.docs.get(self.active) { Some(d) => format!("{}{} - {}", d.doc.name, if d.doc.dirty { " *" } else { "" }, i18n::raw("Lamha")), None => i18n::raw("Lamha").to_string() };
        // only when it changes: every window command asks for another frame, so sending it each frame kept the app drawing nonstop
        if title != self.last_title { self.last_title = title.clone(); ctx.send_viewport_cmd(egui::ViewportCommand::Title(title)); }
    }
}

impl LamhaApp {
    fn handle_keys(&mut self, ctx: &egui::Context) {
        let typing_widget = ctx.wants_keyboard_input();
        let events = ctx.input(|i| i.events.clone());
        let mods = ctx.input(|i| i.modifiers);
        self.space_pan = !typing_widget && self.editing.is_none() && ctx.input(|i| i.key_down(Key::Space));
        // recording a new shortcut in the settings
        if let Some(idx) = self.rec_hk {
            for e in &events {
                if let egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } = e {
                    let k = physical_key.unwrap_or(*key);
                    if k == Key::Escape { self.stop_rec(); break; }
                    let Some(name) = key_name(k) else { continue };
                    let plain = !(modifiers.ctrl || modifiers.alt || modifiers.shift);
                    if plain && (name.len() == 1 || matches!(name.as_str(), "Space" | "Tab" | "Delete" | "Home" | "End" | "PageUp" | "PageDown")) { continue; }
                    let mut s = String::new();
                    if modifiers.ctrl { s.push_str("Ctrl+"); } if modifiers.alt { s.push_str("Alt+"); } if modifiers.shift { s.push_str("Shift+"); }
                    s.push_str(&name);
                    *hk_field(&mut self.s_edit, idx) = s;
                    self.stop_rec();
                    break;
                }
            }
            return;
        }
        // text typed straight onto the image
        if let Some(id) = self.editing {
            let mut done = false; let mut changed = false;
            let mut edits: Vec<(Option<String>, bool)> = Vec::new();
            for e in &events {
                match e {
                    egui::Event::Text(t) => { edits.push((Some(t.clone()), false)); }
                    egui::Event::Paste(t) => { edits.push((Some(t.clone()), false)); }
                    egui::Event::Key { key: Key::Backspace, pressed: true, .. } => edits.push((None, true)),
                    egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. } => { if modifiers.ctrl { done = true } else { edits.push((Some("\n".into()), false)) } }
                    egui::Event::Key { key: Key::Escape, pressed: true, .. } => done = true,
                    _ => {}
                }
            }
            if let Some(o) = self.obj_mut(id) {
                if let Kind::Text { text, .. } = &mut o.kind {
                    for (s, back) in edits { if back { text.pop(); } else if let Some(s) = s { text.push_str(&s); } changed = true; }
                }
            }
            if changed { if let Some(dv) = self.cur() { dv.doc.touch(); } }
            if done { self.finish_text(); }
            return;
        }
        // egui reports Ctrl+V only when the clipboard holds text, so on Windows the key itself is watched
        #[cfg(windows)]
        let win_paste = crate::win::ctrl_v_pressed(&self.shared);
        if typing_widget || self.dialog != Dialog::None { return; }
        #[cfg(windows)]
        if win_paste { self.paste(); }
        let mut copied = false;
        for e in &events {
            match e {
                egui::Event::Copy => { if !copied { copied = true; if self.area.is_some() { self.copy_area(); } else { self.copy_image(); } } }
                egui::Event::Cut => { if !copied { copied = true; if self.area.is_some() { self.cut_area(); } else { self.copy_image(); } } }
                #[cfg(not(windows))]
                egui::Event::Paste(_) => self.paste(),
                egui::Event::Key { key, pressed: true, modifiers, .. } => {
                    let k = *key;
                    if modifiers.command {
                        match k {
                            Key::Z if modifiers.shift => self.redo(),
                            Key::Z => self.undo(),
                            Key::Y => self.redo(),
                            Key::S if modifiers.shift => self.save(true),
                            Key::S if modifiers.alt => self.open_save_all(),
                            Key::S => self.save(false),
                            Key::O => self.open_dialog(),
                            Key::D => self.duplicate_sel(),
                            Key::V => self.paste(),
                            Key::C => { if !copied { copied = true; if self.area.is_some() { self.copy_area(); } else { self.copy_image(); } } }
                            Key::X => { if !copied { copied = true; if self.area.is_some() { self.cut_area(); } else { self.copy_image(); } } }
                            Key::A => { if let Some(d) = self.docs.get(self.active) { let sz = d.doc.size(); self.set_tool(Tool::Area); self.area = Some(Rect::from_min_size(Pos2::ZERO, sz)); } }
                            Key::W => { if !self.docs.is_empty() { self.request_close_tab(self.active) } }
                            Key::Num0 => { if let Some(d) = self.cur() { d.fit_pending = true } }
                            Key::Num1 => { if let Some(d) = self.cur() { d.zoom = 1.0; d.pan = Vec2::ZERO; } }
                            Key::Plus | Key::Equals => self.zoom_by(1.25),
                            Key::Minus => self.zoom_by(0.8),
                            Key::Tab if modifiers.shift => self.next_image(-1),
                            Key::Tab => self.next_image(1),
                            Key::PageDown => self.next_image(1),
                            Key::PageUp => self.next_image(-1),
                            Key::N => self.capture(CaptureKind::Region, 0),
                            Key::P => self.open_print(),
                            Key::R if modifiers.shift => self.rotate90(false),
                            Key::R => self.rotate90(true),
                            _ => {}
                        }
                        continue;
                    }
                    match k {
                        Key::Delete | Key::Backspace => { if self.tool == Tool::Area && self.area.is_some() { self.clear_area(); } else { self.delete_sel() } }
                        // Esc, one step at a time: leave the selection or the tool, then close this image
                        // (the next one shows), and with no image left go back next to the clock
                        Key::Escape => {
                            self.esc_pass = ctx.cumulative_pass_nr();
                            if self.drag.is_some() { self.drag = None; }
                            else if self.tool == Tool::Area && self.area.is_some() { self.area = None }
                            else if self.sel.is_some() { self.sel = None }
                            else if self.tool != Tool::Select { self.set_tool(Tool::Select) }
                            else if !self.docs.is_empty() { self.request_close_tab(self.active) }
                            else { platform::hide_editor(&self.shared) }
                        }
                        Key::PageDown if modifiers.ctrl => self.next_image(1),
                        Key::PageUp if modifiers.ctrl => self.next_image(-1),
                        Key::F2 => self.open_resize(),
                        Key::F1 => { self.dialog = Dialog::Help; }
                        Key::Home => { if let Some(d) = self.cur() { d.fit_pending = true } }
                        Key::Enter => match self.tool { Tool::Area => self.crop_area(), Tool::Rotate => self.apply_rotate(), Tool::Canvas => self.apply_canvas(), Tool::Crop => self.apply_crop(), Tool::Perspective => self.apply_perspective(), Tool::RemoveColors => self.apply_color_removal(), _ => {} },
                        Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => {
                            let s = if mods.shift { 10.0 } else { 1.0 };
                            let d = match k { Key::ArrowLeft => vec2(-s, 0.0), Key::ArrowRight => vec2(s, 0.0), Key::ArrowUp => vec2(0.0, -s), _ => vec2(0.0, s) };
                            if let Some(id) = self.sel { if let Some(dv) = self.docs.get_mut(self.active) { if let Some(o) = dv.doc.objs.iter_mut().find(|o| o.id == id) { o.translate(d); dv.doc.touch(); } } }
                        }
                        _ => {
                            if self.docs.is_empty() { continue; }
                            let name = format!("{:?}", k);
                            if let Some((t, _, _)) = TOOLS.iter().find(|(_, _, key)| *key == name) { self.set_tool(*t); }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    fn rotate90(&mut self, right: bool) { if self.docs.is_empty() { return; } if right { self.flat_op(|i| image::imageops::rotate90(i)); } else { self.flat_op(|i| image::imageops::rotate270(i)); } }
    /// Show the next (or previous) open image
    fn next_image(&mut self, step: i32) {
        let n = self.docs.len() as i32;
        if n == 0 { return; }
        self.finish_text();
        self.active = ((self.active as i32 + step).rem_euclid(n)) as usize;
        self.sel = None;
    }
    fn undo(&mut self) { self.finish_text(); if let Some(d) = self.cur() { d.doc.undo(); } self.sel = None; }
    fn redo(&mut self) { self.finish_text(); if let Some(d) = self.cur() { d.doc.redo(); } self.sel = None; }
    fn zoom_by(&mut self, k: f32) { if let Some(d) = self.cur() { d.zoom = (d.zoom * k).clamp(0.03, 16.0); } }
    fn open_save_all(&mut self) { if !self.docs.is_empty() { let s = self.shared.settings.lock().unwrap().clone(); self.sa_format = s.format; self.sa_dir = s.save_dir; self.dialog = Dialog::SaveAll; } }
    fn request_close_tab(&mut self, i: usize) {
        if self.docs.get(i).map(|d| d.doc.dirty).unwrap_or(false) { self.dialog = Dialog::CloseTab(i); } else { self.close_tab(i); }
    }
    /// Let go of the pictures kept for showing an image (drawn picture, screen tiles, previews, estimates)
    fn release_view(&mut self) {
        self.drawn = None; self.tiles.clear(); self.tile_px.clear(); self.job = None; self.live_tex = None; self.live = None;
        self.cm_preview = None; self.crm.preview = None; self.size_est = None; self.size_job = None;
        self.tex_key = (usize::MAX, 0, 0); self.tiles_dirty = true;
    }
    fn close_tab(&mut self, i: usize) {
        self.finish_text();
        if i < self.docs.len() { self.docs.remove(i); }
        // the pictures kept for the closed image go with it; the ones of a later image move down one place
        match self.drawn.as_ref().map(|d| d.doc) {
            Some(d) if d == i || self.docs.is_empty() => self.release_view(),
            Some(d) if d > i => { if let Some(dr) = self.drawn.as_mut() { dr.doc -= 1; } }
            _ => {}
        }
        if self.docs.is_empty() { self.release_view(); }
        if self.active >= self.docs.len() { self.active = self.docs.len().saturating_sub(1); }
        self.sel = None; self.tex_key = (usize::MAX, 0, 0); self.crop = None; self.quad = None;
        if self.docs.is_empty() { self.tool = Tool::Select; }
    }

    // ------------------------------------------------------------------ bars
    fn tb(&self, ui: &mut egui::Ui, icon: &str, text: &str, enabled: bool) -> egui::Response {
        let b = egui::Button::image_and_text(self.icon(&format!("i_{}", icon), 18.0), text).min_size(vec2(0.0, 32.0)).frame_when_inactive(false);
        ui.add_enabled(enabled, b)
    }
    fn tb_icon(&self, ui: &mut egui::Ui, icon: &str, enabled: bool) -> egui::Response {
        let b = egui::Button::image(self.icon(&format!("i_{}", icon), 18.0)).min_size(vec2(32.0, 32.0)).frame_when_inactive(false);
        ui.add_enabled(enabled, b)
    }
    fn open_resize(&mut self) { if let Some(d) = self.docs.get(self.active) { self.d_w = d.doc.w(); self.d_h = d.doc.h(); self.d_pct = 100.0; self.dialog = Dialog::Resize; } }
    fn open_canvas(&mut self) { if let Some(d) = self.docs.get(self.active) { self.cv_w = d.doc.w() + 80; self.cv_h = d.doc.h() + 80; self.dialog = Dialog::Canvas; } }
    fn open_settings(&mut self) { self.s_edit = self.shared.settings.lock().unwrap().clone(); self.s_msg.clear(); self.rec_hk = None; self.dialog = Dialog::Settings; }
    fn file_menu(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        let has = !self.docs.is_empty();
        ui.set_min_width(300.0);
        let item = |s: &Self, ui: &mut egui::Ui, icon: &str, t: &str, key: &str, en: bool| ui.add_enabled(en, egui::Button::image_and_text(s.icon(&format!("i_{}", icon), 16.0), t).right_text(egui::RichText::new(key).size(12.5).color(p.text2)).frame_when_inactive(false).min_size(vec2(290.0, 28.0)));
        if item(self, ui, "open", tr("Open"), "Ctrl+O", true).clicked() { ui.close(); self.open_dialog(); }
        if item(self, ui, "paste", tr("Paste"), "Ctrl+V", true).clicked() { ui.close(); self.paste(); }
        ui.separator();
        if item(self, ui, "save", tr("Save"), "Ctrl+S", has).clicked() { ui.close(); self.save(false); }
        if item(self, ui, "saveas", tr("Save as"), "Ctrl+Shift+S", has).clicked() { ui.close(); self.save(true); }
        if item(self, ui, "saveall", tr("Save all"), "Ctrl+Alt+S", has).clicked() { ui.close(); self.open_save_all(); }
        if item(self, ui, "print", tr("Print"), "Ctrl+P", has).clicked() { ui.close(); self.open_print(); }
        ui.separator();
        ui.label(egui::RichText::new(tr("Recent files")).font(ui::bold(13.0)).color(p.text2));
        let list = crate::config::recent_list();
        if list.is_empty() { ui.label(egui::RichText::new(tr("Nothing saved yet")).color(p.text2)); }
        let mut open = None;
        for path in &list {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let dir = path.parent().map(|d| d.display().to_string()).unwrap_or_default();
            let exists = path.exists();
            let label = egui::RichText::new(i18n::vis(&name)).color(if exists { p.text } else { p.text2 });
            let b = egui::Button::image_and_text(self.icon(if path.extension().map(|e| e.eq_ignore_ascii_case("pdf")).unwrap_or(false) { "i_saveas" } else { "i_image" }, 16.0), label).frame_when_inactive(false).min_size(vec2(290.0, 28.0));
            if ui.add(b).on_hover_text(format!("{}\n{}", dir, if exists { "" } else { tr("This file is no longer there") })).clicked() { open = Some(path.clone()); ui.close(); }
        }
        if !list.is_empty() {
            ui.separator();
            if item(self, ui, "folder", tr("Open save folder"), "", true).clicked() { let d = self.shared.settings.lock().unwrap().save_dir.clone(); let _ = std::fs::create_dir_all(&d); platform::open_file(Path::new(&d)); ui.close(); }
            if item(self, ui, "close", tr("Clear the list"), "", true).clicked() { crate::config::recent_clear(); ui.close(); }
        }
        if let Some(path) = open {
            if !path.exists() { crate::config::recent_remove(&path); self.say(tr("This file is no longer there").into()); }
            else if path.extension().map(|e| e.eq_ignore_ascii_case("pdf")).unwrap_or(false) { platform::open_file(&path); }
            else { self.open_path(&path); if let Some(d) = self.cur() { d.doc.source_path = None; d.doc.saved_path = Some(path.clone()); } }
        }
    }
    fn image_menu(&mut self, ui: &mut egui::Ui) {
        let has = !self.docs.is_empty();
        ui.set_min_width(210.0);
        ui.add_enabled_ui(has, |ui| {
            let item = |s: &Self, ui: &mut egui::Ui, icon: &str, t: &str| ui.add(egui::Button::image_and_text(s.icon(&format!("i_{}", icon), 16.0), t).frame_when_inactive(false).min_size(vec2(200.0, 28.0)));
            if item(self, ui, "resize", tr("Resize")).clicked() { self.open_resize(); ui.close(); }
            if item(self, ui, "canvas", tr("Canvas size")).clicked() { self.set_tool(Tool::Canvas); ui.close(); }
            if item(self, ui, "image", tr("Colours (black and white, grey...)")).clicked() { self.open_colors(); ui.close(); }
            if item(self, ui, "border", tr("Border")).clicked() { self.dialog = Dialog::Border; ui.close(); }
            if item(self, ui, "watermark", tr("Watermark")).clicked() { self.dialog = Dialog::Watermark; ui.close(); }
            if item(self, ui, "caption", tr("Caption")).clicked() { self.dialog = Dialog::Caption; ui.close(); }
            ui.separator();
            if item(self, ui, "rotate", tr("Rotate by any angle")).clicked() { self.set_tool(Tool::Rotate); ui.close(); }
            if item(self, ui, "rotate", tr("Rotate left  (Ctrl+Shift+R)")).clicked() { self.flat_op(|i| image::imageops::rotate270(i)); ui.close(); }
            if item(self, ui, "rotate", tr("Rotate right  (Ctrl+R)")).clicked() { self.flat_op(|i| image::imageops::rotate90(i)); ui.close(); }
            if item(self, ui, "merge", tr("Flip horizontal")).clicked() { self.flat_op(|i| image::imageops::flip_horizontal(i)); ui.close(); }
            if item(self, ui, "merge", tr("Flip vertical")).clicked() { self.flat_op(|i| image::imageops::flip_vertical(i)); ui.close(); }
            ui.separator();
            if item(self, ui, "eraser", tr("Remove colours")).clicked() { self.set_tool(Tool::RemoveColors); ui.close(); }
            if item(self, ui, "image", tr("Insert image")).clicked() { ui.close(); self.insert_image_dialog(); }
        });
    }
    /// A tool bar button; in a narrow window only its icon shows, with the name on hover
    fn tbc(&self, ui: &mut egui::Ui, icon: &str, text: &str, hint: &str, enabled: bool, compact: bool) -> egui::Response {
        let img = self.icon(&format!("i_{}", icon), 18.0);
        let b = if compact { egui::Button::image(img).min_size(vec2(32.0, 32.0)) } else { egui::Button::image_and_text(img, text).min_size(vec2(0.0, 32.0)) };
        let r = ui.add_enabled(enabled, b.frame_when_inactive(false));
        let tip = if hint.is_empty() { text.to_string() } else if compact { format!("{}  ({})", text, hint) } else { hint.to_string() };
        r.on_hover_text(tip)
    }
    /// The small arrow drawn by hand: some Windows fonts have no arrow character and show a box instead
    fn chevron(ui: &egui::Ui, r: &egui::Response, color: Color32) {
        let c = pos2(r.rect.right() - 11.0, r.rect.center().y + 1.0);
        ui.painter().add(egui::Shape::convex_polygon(vec![c + vec2(-4.0, -2.5), c + vec2(4.0, -2.5), c + vec2(0.0, 2.5)], color, Stroke::NONE));
    }
    /// "More": three dots drawn by hand, since Windows fonts may not have the character
    fn dots(ui: &egui::Ui, r: Rect, color: Color32) {
        let c = r.center();
        for dx in [-6.0, 0.0, 6.0] { ui.painter().circle_filled(c + vec2(dx, 0.0), 2.0, color); }
    }
    fn top_bar(&mut self, ctx: &egui::Context) {
        let p = self.pal();
        let frame = egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(10, 7)).stroke(Stroke::new(1.0_f32, p.border));
        egui::TopBottomPanel::top("top").frame(frame).show(ctx, |ui| {
            if self.dialog != Dialog::None { ui.disable(); } 
            // how much fits: everything with names, icons only, or icons with the rest under a "more" button
            let width = ui.available_width();
            let compact = width < 1120.0;
            let overflow = width < 700.0;
            let tiny = width < 520.0;
            ui::row(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                // capture: main button + menu
                let s = self.shared.settings.lock().unwrap().clone();
                let cap = if tiny { egui::Button::image(self.icon_white("i_region", 18.0)).min_size(vec2(36.0, 32.0)) } else { egui::Button::image_and_text(self.icon_white("i_region", 18.0), egui::RichText::new(tr("Capture")).color(Color32::WHITE)).min_size(vec2(0.0, 32.0)) };
                if ui.add(cap.fill(p.accent).stroke(Stroke::NONE)).on_hover_text(format!("{}  ({})", tr("Capture region"), s.hk_region)).clicked() { self.capture(CaptureKind::Region, 0); }
                let mut req: Option<(CaptureKind, u32)> = None;
                egui::containers::menu::MenuButton::from_button(egui::Button::image(self.icon("i_chevron", 16.0)).min_size(vec2(26.0, 32.0)).frame_when_inactive(false)).ui(ui, |ui| {
                    ui.set_min_width(250.0);
                    for (icon, k, name, key) in [("region", CaptureKind::Region, "Capture region", s.hk_region.clone()), ("full", CaptureKind::Full, "Full screen", s.hk_full.clone()), ("window", CaptureKind::Window, "Window", s.hk_window.clone()), ("scroll", CaptureKind::Scroll, "Scrolling capture", s.hk_scroll.clone())] {
                        let b = egui::Button::image_and_text(self.icon(&format!("i_{}", icon), 16.0), tr(name)).right_text(egui::RichText::new(key).color(p.text2).size(12.5)).frame_when_inactive(false).min_size(vec2(240.0, 28.0));
                        if ui.add(b).clicked() { req = Some((k, 0)); ui.close(); }
                    }
                    ui.separator();
                    for sec in [3u32, 5, 10] {
                        let b = egui::Button::image_and_text(self.icon("i_timer", 16.0), i18n::trf("Region after {} s", &[&sec])).frame_when_inactive(false).min_size(vec2(240.0, 28.0));
                        if ui.add(b).clicked() { req = Some((CaptureKind::Region, sec)); ui.close(); }
                    }
                });
                if let Some((k, d)) = req { self.capture(k, d); }
                ui.separator();
                let has = !self.docs.is_empty();
                let mbtn = |this: &Self, icon: &str, text: &str| {
                    let img = this.icon(&format!("i_{}", icon), 18.0);
                    let b = if compact { egui::Button::image_and_text(img, "    ") } else { egui::Button::image_and_text(img, format!("{}     ", text)) };
                    b.min_size(vec2(0.0, 32.0)).frame_when_inactive(false)
                };
                let (r, _) = egui::containers::menu::MenuButton::from_button(mbtn(self, "folder", tr("File"))).ui(ui, |ui| self.file_menu(ui));
                Self::chevron(ui, &r, p.text2); if compact { r.on_hover_text(tr("File")); }
                if self.tbc(ui, "paste", tr("Paste"), "Ctrl+V", true, compact).clicked() { self.paste(); }
                ui.separator();
                if self.tbc(ui, "save", tr("Save"), "Ctrl+S", has, compact).clicked() { self.save(false); }
                let (cu, cr) = self.docs.get(self.active).map(|d| (d.doc.can_undo(), d.doc.can_redo())).unwrap_or((false, false));
                let (ui_undo, ui_redo) = if i18n::rtl() { ("redo", "undo") } else { ("undo", "redo") };
                if overflow {
                    if self.tb_icon(ui, ui_undo, cu).on_hover_text(format!("{}  Ctrl+Z", tr("Undo"))).clicked() { self.undo(); }
                    // the rest waits under "more"
                    let more = egui::Button::new("").min_size(vec2(34.0, 32.0)).frame_when_inactive(false);
                    let (mr, _) = egui::containers::menu::MenuButton::from_button(more).ui(ui, |ui| {
                        ui.set_min_width(230.0);
                        let it = |this: &Self, ui: &mut egui::Ui, icon: &str, t: &str, k: &str, en: bool| ui.add_enabled(en, egui::Button::image_and_text(this.icon(&format!("i_{}", icon), 16.0), t).right_text(egui::RichText::new(k).color(p.text2).size(12.5)).frame_when_inactive(false).min_size(vec2(220.0, 28.0))).clicked();
                        if it(self, ui, "saveas", tr("Save as"), "Ctrl+Shift+S", has) { self.save(true); ui.close(); }
                        if it(self, ui, "saveall", tr("Save all"), "Ctrl+Alt+S", has) { self.open_save_all(); ui.close(); }
                        if it(self, ui, "copy", tr("Copy"), "Ctrl+C", has) { self.copy_image(); ui.close(); }
                        if it(self, ui, ui_redo, tr("Redo"), "Ctrl+Y", cr) { self.redo(); ui.close(); }
                        ui.separator();
                        let (r, _) = egui::containers::menu::SubMenuButton::from_button(egui::Button::image_and_text(self.icon("i_image", 16.0), tr("Image")).right_text("   ").frame_when_inactive(false).min_size(vec2(220.0, 28.0))).ui(ui, |ui| self.image_menu(ui));
                        let c = pos2(r.rect.right() - 10.0, r.rect.center().y);
                        ui.painter().add(egui::Shape::convex_polygon(vec![c + vec2(-2.5, -4.0), c + vec2(2.5, 0.0), c + vec2(-2.5, 4.0)], p.text2, Stroke::NONE));
                        if it(self, ui, "merge", tr("Merge"), "", true) { self.m_sel = vec![true; self.docs.len()]; self.dialog = Dialog::Merge; ui.close(); }
                    });
                    Self::dots(ui, mr.rect, p.text);
                    mr.on_hover_text(tr("More"));
                } else {
                    if self.tbc(ui, "saveas", tr("Save as"), "Ctrl+Shift+S  (PNG, JPG, PDF, BMP, WebP)", has, compact).clicked() { self.save(true); }
                    if self.tbc(ui, "saveall", tr("Save all"), "Ctrl+Alt+S", has, compact).clicked() { self.open_save_all(); }
                    if self.tbc(ui, "copy", tr("Copy"), "Ctrl+C", has, compact).clicked() { self.copy_image(); }
                    ui.separator();
                    if self.tb_icon(ui, ui_undo, cu).on_hover_text(format!("{}  Ctrl+Z", tr("Undo"))).clicked() { self.undo(); }
                    if self.tb_icon(ui, ui_redo, cr).on_hover_text(format!("{}  Ctrl+Y", tr("Redo"))).clicked() { self.redo(); }
                    ui.separator();
                    let (r, _) = egui::containers::menu::MenuButton::from_button(mbtn(self, "image", tr("Image"))).ui(ui, |ui| self.image_menu(ui));
                    Self::chevron(ui, &r, p.text2); if compact { r.on_hover_text(tr("Image")); }
                    if self.tbc(ui, "merge", tr("Merge"), "", true, compact).clicked() { self.m_sel = vec![true; self.docs.len()]; self.dialog = Dialog::Merge; }
                }
                // far side
                let far = if i18n::rtl() { egui::Layout::left_to_right(egui::Align::Center) } else { egui::Layout::right_to_left(egui::Align::Center) };
                ui.with_layout(far, |ui| {
                    if self.tbc(ui, "settings", tr("Settings"), "", true, compact).clicked() { self.open_settings(); }
                    if self.tb_icon(ui, "help", true).on_hover_text(format!("{}  F1", tr("How to use Lamha"))).clicked() { self.dialog = Dialog::Help; }
                    let theme_icon = if self.dark { "sun" } else { "moon" };
                    if self.tb_icon(ui, theme_icon, true).on_hover_text(tr("Switch light or dark")).clicked() {
                        let t = if self.dark { "light" } else { "dark" };
                        let mut s = self.shared.settings.lock().unwrap(); s.theme = t.into(); s.save();
                        ui::apply_theme(ctx, t);
                    }
                });
            });
        });
    }
    fn flat_op(&mut self, f: impl Fn(&RgbaImage) -> RgbaImage) {
        self.finish_text();
        if let Some(d) = self.cur() { let flat = d.doc.flatten(); let out = f(&flat); d.doc.replace_flat(out); d.fit_pending = true; }
        self.sel = None;
    }
    fn tabs_bar(&mut self, ctx: &egui::Context) {
        if self.docs.is_empty() { return; }
        let p = self.pal();
        let frame = egui::Frame::new().fill(p.panel2).inner_margin(egui::Margin::symmetric(8, 5));
        egui::TopBottomPanel::top("tabs").frame(frame).show(ctx, |ui| {
            if self.dialog != Dialog::None { ui.disable(); }
            let n = self.docs.len();
            // Tabs share the width: they get narrower as more files open, down to about two words.
            // Past that, only some are shown, with arrows to step through them and a list of all files.
            let (min_w, max_w, h, gap, ctl) = (120.0_f32, 230.0_f32, 26.0_f32, 2.0_f32, 26.0_f32);
            let full = ui.available_width();
            let list_w = if n > 1 { ctl + 8.0 } else { 0.0 };
            let fit_all = full - list_w >= n as f32 * (min_w + gap);
            let room = full - list_w - if fit_all { 0.0 } else { 2.0 * (ctl + gap) + 6.0 };
            let vis = if fit_all { n } else { ((room / (min_w + gap)).floor() as usize).clamp(1, n) };
            let per = ((room / vis as f32) - gap).clamp(min_w.min(room.max(40.0)), max_w);
            if self.active < self.tab_first { self.tab_first = self.active; }
            if self.active >= self.tab_first + vis { self.tab_first = self.active + 1 - vis; }
            self.tab_first = self.tab_first.min(n - vis);
            let first = self.tab_first;
            let (hov, hov2) = if self.dark { (Color32::from_white_alpha(14), Color32::from_white_alpha(30)) } else { (Color32::from_black_alpha(12), Color32::from_black_alpha(26)) };
            let mut close = None; let mut switch = None;
            ui::row(ui, |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for i in first..first + vis {
                    let d = &self.docs[i];
                    let active = i == self.active;
                    let (r, resp) = ui.allocate_exact_size(vec2(per, h), egui::Sense::click());
                    let hover = resp.hovered();
                    let fill = if active { if self.dark { Color32::from_rgb(56, 60, 67) } else { Color32::WHITE } } else if hover { hov } else { Color32::TRANSPARENT };
                    ui.painter().rect(r, 6, fill, if active { Stroke::new(1.0_f32, p.border) } else { Stroke::NONE }, egui::StrokeKind::Inside);
                    if active { ui.painter().line_segment([pos2(r.min.x + 6.0, r.max.y - 1.5), pos2(r.max.x - 6.0, r.max.y - 1.5)], Stroke::new(2.0_f32, p.accent)); }
                    // the close button at the far end, the name in the rest
                    let rtl = i18n::rtl();
                    let xr = if rtl { Rect::from_min_size(pos2(r.min.x + 4.0, r.center().y - 9.0), vec2(18.0, 18.0)) } else { Rect::from_min_size(pos2(r.max.x - 22.0, r.center().y - 9.0), vec2(18.0, 18.0)) };
                    let name = format!("{}{}", i18n::vis(&d.doc.name), if d.doc.dirty { " •" } else { "" });
                    let mut job = egui::text::LayoutJob::simple_singleline(name, egui::FontId::proportional(13.0), if active { p.text } else { p.text2 });
                    job.wrap = egui::text::TextWrapping::truncate_at_width(per - 34.0);
                    let g = ui.painter().layout_job(job);
                    let tx = if rtl { r.max.x - 10.0 - g.size().x } else { r.min.x + 10.0 };
                    ui.painter().galley(pos2(tx, r.center().y - g.size().y / 2.0), g, p.text);
                    let xresp = ui.interact(xr, ui.id().with(("tabx", i)), egui::Sense::click());
                    if xresp.hovered() { ui.painter().rect_filled(xr, 4, hov2); }
                    let xc = xr.center(); let xs = Stroke::new(1.4_f32, if xresp.hovered() || active || hover { p.text } else { p.text2 });
                    ui.painter().line_segment([xc + vec2(-4.0, -4.0), xc + vec2(4.0, 4.0)], xs);
                    ui.painter().line_segment([xc + vec2(-4.0, 4.0), xc + vec2(4.0, -4.0)], xs);
                    if xresp.on_hover_text(tr("Close")).clicked() || resp.middle_clicked() { close = Some(i); }
                    else if resp.clicked() { switch = Some(i); }
                    resp.on_hover_text(d.doc.name.clone());
                }
                if n > 1 {
                    let far = if i18n::rtl() { egui::Layout::left_to_right(egui::Align::Center) } else { egui::Layout::right_to_left(egui::Align::Center) };
                    ui.with_layout(far, |ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        let chev = |ui: &egui::Ui, r: Rect, dir: Vec2, on: bool| {
                            let c = r.center(); let st = Stroke::new(1.8_f32, if on { p.text } else { p.text2.gamma_multiply(0.5) });
                            let side = vec2(dir.y, -dir.x);
                            ui.painter().line_segment([c - dir * 2.5 + side * 5.0, c + dir * 2.5], st);
                            ui.painter().line_segment([c - dir * 2.5 - side * 5.0, c + dir * 2.5], st);
                        };
                        // the list of all open files
                        let lr = ui.add(egui::Button::new("").min_size(vec2(ctl, h)).frame_when_inactive(false).corner_radius(6)).on_hover_text(tr("All open files"));
                        chev(ui, lr.rect, vec2(0.0, 1.0), true);
                        egui::Popup::menu(&lr).show(|ui| {
                            ui.set_min_width(260.0);
                            egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                                for (i, d) in self.docs.iter().enumerate() {
                                    let t = format!("{}{}", i18n::vis(&d.doc.name), if d.doc.dirty { " •" } else { "" });
                                    if ui.add(egui::Button::new(t).selected(i == self.active).min_size(vec2(250.0, 26.0))).clicked() { switch = Some(i); ui.close(); }
                                }
                            });
                        });
                        if !fit_all {
                            ui.add_space(4.0);
                            // next and previous file (in the reading direction)
                            let (fwd, back) = if i18n::rtl() { (vec2(-1.0, 0.0), vec2(1.0, 0.0)) } else { (vec2(1.0, 0.0), vec2(-1.0, 0.0)) };
                            let can_next = self.active + 1 < n; let can_prev = self.active > 0;
                            let nr = ui.add_enabled(can_next, egui::Button::new("").min_size(vec2(ctl, h)).frame_when_inactive(false).corner_radius(6)).on_hover_text(tr("Next file (Ctrl+Tab)"));
                            chev(ui, nr.rect, fwd, can_next);
                            if nr.clicked() { switch = Some(self.active + 1); }
                            let pr = ui.add_enabled(can_prev, egui::Button::new("").min_size(vec2(ctl, h)).frame_when_inactive(false).corner_radius(6)).on_hover_text(tr("Previous file (Ctrl+Shift+Tab)"));
                            chev(ui, pr.rect, back, can_prev);
                            if pr.clicked() { switch = Some(self.active - 1); }
                        }
                    });
                }
            });
            if let Some(i) = switch { self.switch_tab(i); }
            if let Some(i) = close { self.request_close_tab(i); }
        });
    }
    fn switch_tab(&mut self, i: usize) {
        if i >= self.docs.len() || i == self.active { return; }
        self.finish_text(); self.active = i; self.sel = None; self.crop = None; self.quad = None;
        if matches!(self.tool, Tool::Crop | Tool::Perspective | Tool::RemoveColors | Tool::Rotate | Tool::Canvas) { self.tool = Tool::Select; }
    }
    fn status_bar(&mut self, ctx: &egui::Context) {
        let p = self.pal();
        let frame = egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(12, 4)).stroke(Stroke::new(1.0_f32, p.border));
        egui::TopBottomPanel::bottom("status").frame(frame).show(ctx, |ui| {
            if self.dialog != Dialog::None { ui.disable(); } 
            ui::row(ui, |ui| {
                if let Some(d) = self.docs.get(self.active) {
                    ui.label(egui::RichText::new(format!("{} × {}", d.doc.w(), d.doc.h())).color(p.text2));
                    if let Some(pt) = self.hover_doc { ui.label(egui::RichText::new(format!("{:.0}, {:.0}", pt.x, pt.y)).color(p.text2)); }
                    if let Some(t) = self.size_text(ui.ctx()) { ui.separator(); ui.label(egui::RichText::new(t).color(p.text2)).on_hover_text(tr("About how big the file will be when saved, with the save settings")); }
                    ui.separator();
                    let (tname, _) = TOOLS.iter().find(|(x, _, _)| *x == self.tool).map(|(_, n, k)| (*n, *k)).unwrap_or(("", ""));
                    ui.label(egui::RichText::new(tr(tname)).strong().color(p.accent));
                    let room = ui.available_width() - 175.0;
                    if ui.ctx().content_rect().width() > 940.0 && room > 60.0 {
                        ui.allocate_ui_with_layout(vec2(room, ui.available_height()), ui.layout().clone(), |ui| ui.add(egui::Label::new(egui::RichText::new(tr(self.hint())).color(p.text2)).truncate()));
                    }
                    let far = if i18n::rtl() { egui::Layout::left_to_right(egui::Align::Center) } else { egui::Layout::right_to_left(egui::Align::Center) };
                    ui.with_layout(far, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        let z = self.docs[self.active].zoom;
                        let small = |s: &Self, ui: &mut egui::Ui, ic: &str| ui.add(egui::Button::image(s.icon(&format!("i_{}", ic), 15.0)).frame_when_inactive(false).min_size(vec2(26.0, 24.0)));
                        if small(self, ui, "plus").clicked() { self.zoom_by(1.25); }
                        if ui.add(egui::Button::new(format!("{:.0}%", z * 100.0)).frame_when_inactive(false).min_size(vec2(54.0, 24.0))).on_hover_text("1:1  (Ctrl+1)").clicked() { if let Some(d) = self.cur() { d.zoom = 1.0; d.pan = Vec2::ZERO; } }
                        if small(self, ui, "minus").clicked() { self.zoom_by(0.8); }
                        if small(self, ui, "fit").on_hover_text(format!("{}  (Ctrl+0)", tr("Fit to window"))).clicked() { if let Some(d) = self.cur() { d.fit_pending = true; } }
                    });
                } else { ui.label(egui::RichText::new(tr("Ready")).color(p.text2)); }
            });
        });
    }
    /// "≈ 1.2 MB PNG": the size of the picture saved as it is now, worked out on another thread a moment after the last change
    fn size_text(&mut self, ctx: &egui::Context) -> Option<String> {
        let ai = self.active;
        let dv = self.docs.get(ai)?;
        let (fmt, ex) = { let s = self.shared.settings.lock().unwrap(); (if dv.doc.pdf.is_some() { "pdf".to_string() } else { s.format.clone() }, s.export()) };
        let key = SizeKey { doc: ai, rev: dv.doc.rev, name: dv.doc.name.clone(), how: format!("{} {} {} {} {}", fmt, ex.jpg_q, ex.pdf_q, ex.max_side, ex.png_small) };
        if self.size_seen.0 != key { self.size_seen = (key.clone(), Instant::now()); }
        // a result came back
        if let Some((k, rx)) = &self.size_job {
            match rx.try_recv() {
                Ok(n) => { if let Some(n) = n { self.size_est = Some((k.clone(), n)); } self.size_job = None; }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.size_job = None,
                Err(_) => ctx.request_repaint_after(Duration::from_millis(250)),
            }
        }
        let fresh = self.size_est.as_ref().map(|(k, _)| *k == key).unwrap_or(false);
        if !fresh && self.size_job.is_none() {
            let wait = Duration::from_millis(1200);
            let since = self.size_seen.1.elapsed();
            if since >= wait {
                let dv = &self.docs[ai];
                let objs = dv.doc.objs.clone();
                let plain = dv.doc.base.clone();
                let (tx, rx) = std::sync::mpsc::channel();
                let ext = fmt.clone();
                std::thread::Builder::new().name("size".into()).spawn(move || {
                    platform::low_priority();
                    let _ = tx.send(estimate_size(&plain, &objs, &ext, &ex));
                }).ok()?;
                self.size_job = Some((key.clone(), rx));
                ctx.request_repaint_after(Duration::from_millis(250));
            } else { ctx.request_repaint_after(wait - since); }
        }
        // the last result stays shown (greyed by the "≈") while a newer one is worked out
        let (k, n) = self.size_est.as_ref().filter(|(k, _)| k.doc == ai && k.name == key.name && k.how == key.how)?;
        let _ = k;
        let mb = *n as f64 / 1_048_576.0;
        let size = if mb >= 1.0 { format!("{:.1} MB", mb) } else { format!("{:.0} KB", (*n as f64 / 1024.0).max(1.0)) };
        Some(format!("≈ {} {}", size, fmt.to_uppercase()))
    }
    fn hint(&self) -> &'static str {
        match self.tool {
            Tool::Select => "Click an item to move it, drag the dots to rotate or resize. Delete removes, Ctrl+D duplicates.",
            Tool::Area => "Drag to select part of the image. Drag from inside it to move it, with Ctrl to move a copy. Enter crops, Ctrl+C copies, Delete clears.",
            Tool::Rotate => "Drag on the image to turn it, or type the angle. Shift keeps steps of 15 degrees. Enter applies.",
            Tool::Canvas => "Drag the edges in to cut off extra parts, or out to add space. Enter applies.",
            Tool::Pan => "Drag to move around. Ctrl + mouse wheel zooms.",
            Tool::Arrow => "Drag to draw. Shift keeps 45 degree angles.",
            Tool::Shape => "Drag to draw. Shift keeps the same width and height.",
            Tool::Pen => "Draw freely.", Tool::Highlighter => "Drag over text to highlight it. Hold Shift for a straight line.",
            Tool::Text => "Click and type. Enter for a new line, Esc to finish.",
            Tool::Stamp => "Click to place the next number. Drag to add a pointer.",
            Tool::Blur | Tool::Pixelate => "Drag over the area to hide.", Tool::Spotlight => "Drag over the area to keep bright.",
            Tool::Crop => "Adjust the frame, then press Enter or Apply.", Tool::Perspective => "Drag the 4 corners, then press Enter or Apply.",
            Tool::Eyedrop => "Click to take a colour from the image.",
            Tool::RemoveColors => "Click colours to remove (up to 16). Drag to limit the area.",
        }
    }

    fn about(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        let logo = self.logo(ui.ctx());
        ui::row(ui, |ui| {
            ui.add(egui::Image::from_texture(egui::load::SizedTexture::new(logo.id(), vec2(64.0, 64.0))));
            ui::column(ui, |ui| {
                ui.label(egui::RichText::new(if i18n::rtl() { i18n::vis("لمحة") } else { "Lamha".into() }).font(ui::bold(20.0)).color(p.accent));
                ui.label(egui::RichText::new(format!("{}  {}", tr("Screen capture and image editor for Windows"), crate::update::VERSION_LABEL)).color(p.text2));
            });
        });
        ui.add_space(4.0);
        const EMAIL: &str = "simplemason.sm@gmail.com";
        ui::row(ui, |ui| { ui.label(egui::RichText::new(tr("Developer")).color(p.text2)); ui.label(if i18n::rtl() { i18n::vis("سعد محمود") } else { "Saad Mahmoud".into() }); });
        ui::row(ui, |ui| {
            ui.label(egui::RichText::new(tr("Email")).color(p.text2));
            if ui.link(EMAIL).on_hover_text(tr("Copy email")).clicked() { ui.ctx().copy_text(EMAIL.into()); self.say(tr("Copied").into()); }
        });
        ui.add_space(8.0);
        ui::section(ui, tr("Problem log"), &p);
        let n = crate::crashlog::count();
        ui::para(ui, "When Lamha crashes or closes unexpectedly, it writes what happened and what was open into a table (errors.csv), so the problem can be found and fixed later.", p.text2);
        ui.label(if n == 0 { tr("No problems recorded.").to_string() } else { i18n::trf("{} problems recorded.", &[&n]) });
        ui::row(ui, |ui| {
            if ui.add_enabled(n > 0, egui::Button::new(tr("Open the problem log"))).clicked() { platform::open_file(&crate::crashlog::table_path()); }
            if ui.button(tr("Show the folder")).clicked() { platform::reveal_file(&crate::crashlog::table_path()); }
            if ui.add_enabled(n > 0, egui::Button::new(tr("Clear"))).clicked() { crate::crashlog::clear(); }
        });
    }
    fn logo(&mut self, ctx: &egui::Context) -> TextureHandle {
        if let Some(t) = self.icons.get("logo") { return t.clone(); }
        let img = image::load_from_memory(include_bytes!("../assets/icon256.png")).map(|i| i.to_rgba8()).unwrap_or_else(|_| RgbaImage::new(1, 1));
        let ci = ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        let t = ctx.load_texture("logo", ci, TextureOptions::LINEAR);
        self.icons.insert("logo".into(), t.clone());
        t
    }
    fn welcome(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        let s = self.shared.settings.lock().unwrap().clone();
        // everything shrinks with the window
        let (aw, ah) = (ui.available_width(), ui.available_height());
        let k = (aw / 820.0).min(ah / 620.0).clamp(0.45, 1.0);
        let cols = if aw >= 770.0 { 3 } else if aw >= 520.0 { 2 } else { 1 };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| ui.vertical_centered(|ui| {
            ui.add_space((ah * 0.12 * k).max(12.0));
            let logo = self.logo(ui.ctx());
            ui.add(egui::Image::from_texture(egui::load::SizedTexture::new(logo.id(), Vec2::splat(96.0 * k))));
            ui.label(egui::RichText::new(if i18n::rtl() { i18n::vis("لمحة") } else { "Lamha".into() }).font(ui::bold((38.0 * k).max(22.0))).color(p.accent));
            ui.label(egui::RichText::new(tr("Screen capture and image editor")).size(16.0).color(p.text2));
            ui.add_space(26.0 * k);
            let cards: Vec<(&str, &str, String, u8)> = vec![
                ("region", "Capture region", s.hk_region.clone(), 0), ("full", "Full screen", s.hk_full.clone(), 1), ("window", "Window", s.hk_window.clone(), 2),
                ("scroll", "Scrolling capture", s.hk_scroll.clone(), 3), ("open", "Open image", "Ctrl+O".into(), 4), ("paste", "Paste image", "Ctrl+V".into(), 5),
            ];
            // in Arabic the first card of each row sits on the right
            let cards: Vec<(&str, &str, String, u8)> = if i18n::rtl() { cards.chunks(cols).flat_map(|c| c.iter().rev().cloned()).collect() } else { cards };
            let mut act = None;
            let w = cols as f32 * 236.0 + (cols as f32 - 1.0) * 12.0;
            ui.allocate_ui(vec2(w, 180.0), |ui| {
                egui::Grid::new("wel").spacing([12.0, 12.0]).show(ui, |ui| {
                    for (i, (icon, name, key, a)) in cards.iter().enumerate() {
                        let resp = egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0_f32, p.border)).corner_radius(10).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
                            ui.set_min_size(vec2(206.0, 44.0));
                            ui::row(ui, |ui| {
                                ui.add(self.icon(&format!("i_{}", icon), 26.0));
                                ui::column(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(egui::RichText::new(tr(name)).font(ui::bold(14.5)).color(p.text));
                                    ui.label(egui::RichText::new(key.as_str()).size(12.5).color(p.text2));
                                });
                            });
                        }).response.interact(Sense::click());
                        if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                        if resp.clicked() { act = Some(*a); }
                        if i % cols == cols - 1 { ui.end_row(); }
                    }
                });
            });
            match act { Some(0) => self.capture(CaptureKind::Region, 0), Some(1) => self.capture(CaptureKind::Full, 0), Some(2) => self.capture(CaptureKind::Window, 0), Some(3) => self.capture(CaptureKind::Scroll, 0), Some(4) => self.open_dialog(), Some(5) => self.paste(), _ => {} }
            ui.add_space(18.0);
            ui.label(egui::RichText::new(tr("You can also drag image files into this window.")).color(p.text2));
            ui.label(egui::RichText::new(tr("Lamha keeps running next to the clock; the shortcuts work from anywhere.")).color(p.text2));
        }));
    }

    /// One strip of tool buttons. What does not fit goes into a "more" menu, so every tool can always be reached.
    fn tool_strip(&mut self, ui: &mut egui::Ui, tools: &[Tool], vertical: bool, cols: usize, icon: f32) {
        let p = self.pal();
        let has = !self.docs.is_empty();
        let (bw, bh) = (icon + 20.0, icon + 12.0);
        let gap = 2.0;
        let sep = 9.0;
        let groups = |t: &Tool| matches!(t, Tool::Arrow | Tool::Blur | Tool::Crop | Tool::Eyedrop);
        let avail = if vertical { ui.available_height() } else { ui.available_width() };
        let step = if vertical { bh + gap } else { bw + gap };
        let lines_needed = tools.len().div_ceil(cols);
        let seps = if cols == 1 { tools.iter().skip(1).filter(|t| groups(t)).count() } else { 0 };
        let full_len = lines_needed as f32 * step + seps as f32 * sep;
        let (shown, more): (Vec<Tool>, Vec<Tool>) = if full_len <= avail { (tools.to_vec(), Vec::new()) } else {
            let lines = ((avail - step) / step).floor().max(1.0) as usize;
            let n = (lines * cols).min(tools.len());
            (tools[..n].to_vec(), tools[n..].to_vec())
        };
        let use_seps = more.is_empty() && cols == 1;
        let button = |this: &mut Self, ui: &mut egui::Ui, t: Tool| {
            let (name, key) = TOOLS.iter().find(|(x, _, _)| *x == t).map(|(_, n, k)| (*n, *k)).unwrap_or(("", ""));
            let img = this.icon(&format!("tool{:?}", t), icon);
            let b = egui::Button::image(img).selected(this.tool == t).min_size(vec2(bw, bh)).frame_when_inactive(false).corner_radius(8);
            let r = ui.add_enabled(has, b).on_hover_text(format!("{}  ({})", tr(name), key));
            if this.tool == t && has {
                let pal = this.pal();
                ui.painter().rect_stroke(r.rect.shrink(1.0), 8, Stroke::new(2.0_f32, pal.accent), egui::StrokeKind::Inside);
            }
            if r.clicked() { this.set_tool(t); }
            r.context_menu(|ui| {
                if ui.button(tr("Hide this tool")).clicked() {
                    {
                        let mut s = this.shared.settings.lock().unwrap();
                        let n = format!("{:?}", t);
                        if !s.tb_hidden.contains(&n) { s.tb_hidden.push(n); }
                        s.save();
                    }
                    this.say(tr("Hidden. Settings > Tool bar shows it again.").into());
                    ui.close();
                }
                if ui.button(tr("Customise the tool bar...")).clicked() { this.open_settings(); ui.close(); }
            });
        };
        let more_menu = |this: &mut Self, ui: &mut egui::Ui| {
            if more.is_empty() { return; }
            let active = more.contains(&this.tool);
            let r = ui.add(egui::Button::new("").selected(active).min_size(vec2(bw, bh)).frame_when_inactive(false).corner_radius(8))
                .on_hover_text(tr("More tools"));
            Self::dots(ui, r.rect, p.text);
            if active && has { ui.painter().rect_stroke(r.rect.shrink(1.0), 8, Stroke::new(2.0_f32, p.accent), egui::StrokeKind::Inside); }
            egui::Popup::menu(&r).show(|ui| {
                ui.set_min_width(220.0);
                for t in &more {
                    let (name, key) = TOOLS.iter().find(|(x, _, _)| x == t).map(|(_, n, k)| (*n, *k)).unwrap_or(("", ""));
                    let b = egui::Button::image_and_text(this.icon(&format!("tool{:?}", t), 18.0), format!("{}  ({})", tr(name), key)).selected(this.tool == *t).min_size(vec2(210.0, 28.0));
                    if ui.add_enabled(has, b).clicked() { this.set_tool(*t); ui.close(); }
                }
            });
        };
        if vertical {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing = vec2(gap, gap);
                if cols == 1 {
                    for (i, t) in shown.iter().enumerate() {
                        if use_seps && i > 0 && groups(t) { ui.add_space(2.0); let r = ui.available_rect_before_wrap(); ui.painter().hline(r.x_range().shrink(6.0), r.min.y, Stroke::new(1.0_f32, p.border)); ui.add_space(5.0); }
                        button(self, ui, *t);
                    }
                } else {
                    for pair in shown.chunks(cols) { ui.horizontal(|ui| { for t in pair { button(self, ui, *t); } }); }
                }
                more_menu(self, ui);
            });
        } else {
            let lay = if i18n::rtl() { egui::Layout::right_to_left(egui::Align::Center) } else { egui::Layout::left_to_right(egui::Align::Center) };
            ui.allocate_ui_with_layout(vec2(ui.available_width(), bh + 2.0), lay, |ui| {
                ui.spacing_mut().item_spacing = vec2(gap, gap);
                for (i, t) in shown.iter().enumerate() {
                    if use_seps && i > 0 && groups(t) { ui.separator(); }
                    button(self, ui, *t);
                }
                more_menu(self, ui);
            });
        }
    }

    // ------------------------------------------------------------------ properties panel
    fn color_row(&mut self, ui: &mut egui::Ui, hl: bool) -> Option<Rgba> {
        let mut picked = None;
        let cur = if hl { self.st.hl_color } else { self.st.color };
        let pal: Vec<[u8; 3]> = if hl { HL_PALETTE.to_vec() } else { PALETTE.to_vec() };
        let ring = if self.dark { Color32::WHITE } else { Color32::from_rgb(30, 34, 40) };
        let border = self.pal().border;
        ui::grid_box(ui, |ui| { egui::Grid::new(if hl { "hlpal" } else { "pal" }).spacing([6.0, 6.0]).show(ui, |ui| {
            for (i, c) in pal.iter().enumerate() {
                let col = Color32::from_rgb(c[0], c[1], c[2]);
                let (r, resp) = ui.allocate_exact_size(vec2(34.0, 24.0), Sense::click());
                ui.painter().rect_filled(r, 6.0, col);
                ui.painter().rect_stroke(r, 6.0, Stroke::new(1.0_f32, border), StrokeKind::Inside);
                if cur.0[..3] == c[..] { ui.painter().rect_stroke(r.expand(2.0), 7.0, Stroke::new(2.0_f32, ring), StrokeKind::Outside); }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { picked = Some(Rgba([c[0], c[1], c[2], 255])); }
                if i % 6 == 5 { ui.end_row(); }
            }
        }); });
        let mut c = rgba_c32(cur);
        ui::row(ui, |ui| { ui.label(tr("Custom")); if ui.color_edit_button_srgba(&mut c).changed() { picked = Some(c32_rgba(c)); } });
        picked
    }
    fn props_panel(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        if self.docs.is_empty() {
            ui::section(ui, tr("Tips"), &p);
            ui::para(ui, "After selecting an area you can Edit, Save directly, Copy, or start a Scrolling capture. Click a window instead of dragging to capture just that window.", p.text2);
            return;
        }
        let sel_obj = self.sel.and_then(|id| self.obj(id)).cloned();
        let sel_kind = sel_obj.as_ref().map(|o| o.kind_name());
        let ctx_kind = sel_kind.unwrap_or(match self.tool {
            Tool::Arrow => "arrow", Tool::Shape => "shape", Tool::Pen => "pen", Tool::Highlighter => "highlighter", Tool::Text => "text", Tool::Stamp => "stamp",
            Tool::Blur => "blur", Tool::Pixelate => "pixelate", Tool::Spotlight => "spotlight", Tool::Crop => "crop", Tool::Perspective => "perspective",
            Tool::Eyedrop => "eyedrop", Tool::RemoveColors => "removecolors", Tool::Area => "area", Tool::Rotate => "rotateimg", Tool::Canvas => "canvasedit", _ => "none",
        });
        macro_rules! apply { ($f:expr) => { self.apply_style_to_sel($f); } }
        // title of what is being edited
        let title = match ctx_kind { "arrow" => "Arrow", "shape" => "Shapes", "pen" => "Pen", "highlighter" => "Highlighter", "text" => "Text", "stamp" => "Auto numbering",
            "blur" => "Blur", "pixelate" => "Pixelate", "spotlight" => "Spotlight", "crop" => "Crop", "perspective" => "Corner crop (scanner)", "eyedrop" => "Pick a colour",
            "removecolors" => "Remove colours", "image" => "Image", "area" => "Selection", "rotateimg" => "Rotate the image", "canvasedit" => "Canvas size", _ => "Quick actions" };
        ui.label(egui::RichText::new(tr(title)).font(ui::bold(16.0)).color(p.text));

        if matches!(ctx_kind, "arrow" | "shape" | "pen" | "text" | "stamp") {
            ui::section(ui, tr("Colour"), &p);
            if let Some(c) = self.color_row(ui, false) { self.st.color = c; apply!(|o: &mut Obj, _s: &Style| { o.color = c; }); }
        }
        if ctx_kind == "highlighter" {
            ui::section(ui, tr("Colour"), &p);
            if let Some(c) = self.color_row(ui, true) { self.st.hl_color = c; apply!(|o: &mut Obj, _s: &Style| { o.color = c; }); }
            let mut w = self.st.hl_width;
            if ui::slider(ui, tr("Thickness"), &mut w, 6.0..=80.0) { self.st.hl_width = w; apply!(|o: &mut Obj, _s: &Style| { o.width = w; }); }
        }
        if ctx_kind == "arrow" {
            ui::section(ui, tr("Arrow style"), &p);
            let mut pick = None;
            ui::grid_box(ui, |ui| { egui::Grid::new("arrows").spacing([4.0, 4.0]).show(ui, |ui| {
                for (i, (name, _)) in ARROW_PRESETS.iter().enumerate() {
                    if ui.add(egui::Button::image(self.icon(&format!("arrow{}", i), 34.0)).selected(self.st.arrow == i).frame_when_inactive(false)).on_hover_text(*name).clicked() { pick = Some(i); }
                    if i % 5 == 4 { ui.end_row(); }
                }
            }); });
            if let Some(i) = pick {
                self.st.arrow = i; let st = ARROW_PRESETS[i].1;
                apply!(move |o: &mut Obj, _s: &Style| { if let Kind::Arrow { a, b, ctrl, style } = &mut o.kind { if st.body == Body::Curved && style.body != Body::Curved { *ctrl = default_ctrl(*a, *b); } *style = st; } });
            }
        }
        if ctx_kind == "shape" {
            ui::section(ui, tr("Shape"), &p);
            let mut pick = None;
            ui::grid_box(ui, |ui| { egui::Grid::new("shapes").spacing([4.0, 4.0]).show(ui, |ui| {
                for (i, (name, sk)) in SHAPES.iter().enumerate() {
                    if ui.add(egui::Button::image(self.icon(&format!("shape{}", i), 30.0)).selected(self.st.shape == *sk).frame_when_inactive(false)).on_hover_text(*name).clicked() { pick = Some(*sk); }
                    if i % 6 == 5 { ui.end_row(); }
                }
            }); });
            if let Some(sk) = pick { self.st.shape = sk; apply!(move |o: &mut Obj, _s: &Style| { if let Kind::Shape { shape, .. } = &mut o.kind { *shape = sk; } }); }
            ui::section(ui, tr("Fill"), &p);
            ui::row(ui, |ui| {
                let mut f = self.st.fill;
                if ui.add(egui::Button::new(tr("None")).selected(f.is_none())).clicked() { f = None; }
                if ui.add(egui::Button::new(tr("Light")).selected(f.map(|c| c.0[3] < 255).unwrap_or(false))).clicked() { f = Some(self.st.color.with_alpha(0.25)); }
                if ui.add(egui::Button::new(tr("Solid")).selected(f.map(|c| c.0[3] == 255).unwrap_or(false))).clicked() { f = Some(self.st.color); }
                let mut c = rgba_c32(f.unwrap_or(Rgba::WHITE));
                if ui.color_edit_button_srgba(&mut c).changed() { f = Some(c32_rgba(c)); }
                if f != self.st.fill { self.st.fill = f; apply!(move |o: &mut Obj, _s: &Style| { if let Kind::Shape { fill, .. } = &mut o.kind { *fill = f; } }); }
            });
        }
        if matches!(ctx_kind, "arrow" | "shape") {
            ui.add_space(6.0);
            let mut w = self.st.width;
            if ui::slider(ui, tr("Thickness"), &mut w, 1.0..=40.0) { self.st.width = w; apply!(|o: &mut Obj, _s: &Style| { o.width = w; }); }
            let mut dashed = self.st.dashed;
            if ui::check(ui, &mut dashed, tr("Dashed line")) { self.st.dashed = dashed; apply!(|o: &mut Obj, _s: &Style| { o.dashed = dashed; }); }
        }
        if ctx_kind == "pen" {
            let mut w = self.st.pen_width;
            if ui::slider(ui, tr("Thickness"), &mut w, 1.0..=40.0) { self.st.pen_width = w; apply!(|o: &mut Obj, _s: &Style| { o.width = w; }); }
        }
        if ctx_kind == "text" {
            ui::section(ui, tr("Font"), &p);
            let fonts = text::available_fonts();
            let mut font = self.st.font.clone();
            egui::ComboBox::from_id_salt("font").selected_text(font.clone()).width(220.0).show_ui(ui, |ui| { for f in &fonts { ui.selectable_value(&mut font, f.clone(), f); } });
            let mut size = self.st.text_size; let mut bold = self.st.bold; let mut outline = self.st.outline;
            let mut oc = self.st.outline_color; let mut ow = self.st.outline_w;
            let c1 = ui::slider(ui, tr("Size"), &mut size, 8.0..=200.0);
            let c2 = ui::check(ui, &mut bold, tr("Bold"));
            // outline around the letters, in its own colour
            ui::section(ui, tr("Outline"), &p);
            let c3 = ui::check(ui, &mut outline, tr("Outline around the letters"));
            let mut c4 = false;
            if outline {
                ui::row(ui, |ui| {
                    if ui.add(egui::Button::new(tr("Auto")).selected(oc.is_none())).on_hover_text(tr("Black or white, whichever stands out")).clicked() { oc = None; c4 = true; }
                    let mut c = rgba_c32(oc.unwrap_or(self.st.color.contrast()));
                    if ui.color_edit_button_srgba(&mut c).changed() { oc = Some(c32_rgba(c)); c4 = true; }
                });
                let mut pct = ow * 100.0;
                if ui::slider(ui, tr("Outline thickness"), &mut pct, 4.0..=40.0) { ow = pct / 100.0; c4 = true; }
            }
            // fill behind the text, see-through if wanted
            ui::section(ui, tr("Fill"), &p);
            let mut bg = self.st.text_bg;
            ui::row_wrapped(ui, |ui| {
                if ui.add(egui::Button::new(tr("None")).selected(bg.is_none())).clicked() { bg = None; }
                if ui.add(egui::Button::new(tr("White")).selected(bg.map(|b| [b.0[0], b.0[1], b.0[2]]) == Some([255, 255, 255]))).clicked() { bg = Some(Rgba([255, 255, 255, bg.map(|b| b.0[3]).unwrap_or(255)])); }
                if ui.add(egui::Button::new(tr("Yellow")).selected(bg.map(|b| [b.0[0], b.0[1], b.0[2]]) == Some([255, 204, 0]))).clicked() { bg = Some(Rgba([255, 204, 0, bg.map(|b| b.0[3]).unwrap_or(255)])); }
                if ui.add(egui::Button::new(tr("Black")).selected(bg.map(|b| [b.0[0], b.0[1], b.0[2]]) == Some([0, 0, 0]))).clicked() { bg = Some(Rgba([0, 0, 0, bg.map(|b| b.0[3]).unwrap_or(160)])); }
                let mut c = rgba_c32(bg.map(|b| Rgba([b.0[0], b.0[1], b.0[2], 255])).unwrap_or(Rgba::BLACK));
                if ui.color_edit_button_srgba(&mut c).changed() { let a = bg.map(|b| b.0[3]).unwrap_or(255); let n = c32_rgba(c); bg = Some(Rgba([n.0[0], n.0[1], n.0[2], a])); }
            });
            if let Some(b) = bg {
                let mut pct = b.0[3] as f32 / 2.55;
                if ui::slider(ui, tr("Fill strength (%)"), &mut pct, 10.0..=100.0) { bg = Some(Rgba([b.0[0], b.0[1], b.0[2], (pct * 2.55).round() as u8])); }
            }
            // a frame: a shape or a speech bubble around the text
            ui::section(ui, tr("Frame"), &p);
            let mut frame = self.st.text_frame; let mut fc = self.st.frame_color; let mut fw = self.st.frame_w;
            let mut c5 = false;
            ui::row_wrapped(ui, |ui| {
                if ui.add(egui::Button::new(tr("None")).selected(frame.is_none())).clicked() { frame = None; c5 = true; }
                for k in TEXT_FRAMES {
                    let name = match k { ShapeKind::Rect => "Box", ShapeKind::RoundRect => "Rounded box", ShapeKind::Ellipse => "Oval", ShapeKind::Bubble => "Speech bubble", ShapeKind::RoundBubble => "Round speech bubble", ShapeKind::Cloud => "Thought cloud", ShapeKind::Hexagon => "Hexagon", _ => "Slanted box" };
                    if ui.add(egui::Button::new(tr(name)).selected(frame == Some(*k))).clicked() { frame = Some(*k); c5 = true; if bg.is_none() { bg = Some(Rgba::WHITE); } }
                }
            });
            if frame.is_some() {
                ui::row_wrapped(ui, |ui| {
                    ui.label(tr("Frame colour"));
                    let mut c = rgba_c32(fc);
                    if ui.color_edit_button_srgba(&mut c).changed() { fc = c32_rgba(c); c5 = true; }
                });
                if ui::slider(ui, tr("Frame thickness"), &mut fw, 0.0..=20.0) { c5 = true; }
                if matches!(frame, Some(ShapeKind::Bubble) | Some(ShapeKind::RoundBubble)) {
                    ui.label(tr("Tail side"));
                    let mut t = self.st.text_fx.tail;
                    if ui::seg(ui, &mut t, &[(0u8, tr("Bottom left")), (1, tr("Bottom right")), (2, tr("Top left")), (3, tr("Top right"))]) { self.st.text_fx.tail = t; c5 = true; }
                }
            }
            // alignment and spacing
            let mut fx = self.st.text_fx;
            ui::section(ui, tr("Alignment and spacing"), &p);
            ui::seg(ui, &mut fx.align, &[(0u8, tr("Auto")), (1, tr("Left")), (2, tr("Centre")), (3, tr("Right"))]);
            let mut lp = fx.letter * 100.0;
            if ui::slider(ui, tr("Letters (%)"), &mut lp, -5.0..=60.0) { fx.letter = lp / 100.0; }
            let mut ln = fx.line * 100.0;
            if ui::slider(ui, tr("Lines (%)"), &mut ln, 70.0..=250.0) { fx.line = ln / 100.0; }
            // glow or soft coloured shadow
            ui::section(ui, tr("Glow and shadow"), &p);
            ui::seg(ui, &mut fx.effect, &[(0u8, tr("None")), (1, tr("Glow")), (2, tr("Shadow"))]);
            if fx.effect > 0 {
                ui::row_wrapped(ui, |ui| {
                    ui.label(tr("Colour"));
                    let mut c = rgba_c32(fx.effect_color);
                    if ui.color_edit_button_srgba(&mut c).changed() { fx.effect_color = c32_rgba(c); }
                });
                let mut es = fx.effect_size * 100.0;
                if ui::slider(ui, tr("Size (%)"), &mut es, 5.0..=80.0) { fx.effect_size = es / 100.0; }
            }
            // two-colour letters
            ui::section(ui, tr("Colour gradient"), &p);
            let mut g = fx.gradient.is_some();
            ui::row_wrapped(ui, |ui| {
                if ui.checkbox(&mut g, tr("From the text colour to")).changed() { fx.gradient = if g { Some(Rgba([255, 59, 48, 255])) } else { None }; }
                if let Some(gc) = fx.gradient {
                    let mut c = rgba_c32(gc);
                    if ui.color_edit_button_srgba(&mut c).changed() { fx.gradient = Some(c32_rgba(c)); }
                }
            });
            if fx != self.st.text_fx { fx.tail = self.st.text_fx.tail; self.st.text_fx = fx; c5 = true; }
            let fx = self.st.text_fx;
            if font != self.st.font || c1 || c2 || c3 || c4 || c5 || bg != self.st.text_bg {
                self.st.font = font.clone(); self.st.text_size = size; self.st.bold = bold; self.st.outline = outline; self.st.text_bg = bg;
                self.st.outline_color = oc; self.st.outline_w = ow; self.st.text_frame = frame; self.st.frame_color = fc; self.st.frame_w = fw;
                apply!(move |o: &mut Obj, _s: &Style| { if let Kind::Text { style, .. } = &mut o.kind {
                    style.font = font.clone(); style.size = size; style.bold = bold; style.outline = outline; style.bg = bg;
                    style.outline_color = oc; style.outline_w = ow; style.frame = frame; style.frame_color = fc; style.frame_w = fw; style.fx = fx;
                } });
            }
            if let Some(id) = self.sel.or(self.editing) {
                ui::section(ui, tr("Text"), &p);
                let mut t = match self.obj(id).map(|o| o.kind.clone()) { Some(Kind::Text { text, .. }) => text, _ => String::new() };
                if text_field(ui, &mut t, true).changed() {
                    let t2 = t.clone();
                    apply!(move |o: &mut Obj, _s: &Style| { if let Kind::Text { text, .. } = &mut o.kind { *text = t2.clone(); } });
                }
            } else { ui::para(ui, "Double-click a text on the image to edit it.", p.text2); }
        }
        if ctx_kind == "stamp" {
            ui::section(ui, tr("Number shape"), &p);
            let mut pick = None;
            ui::grid_box(ui, |ui| { egui::Grid::new("stamps").spacing([4.0, 4.0]).show(ui, |ui| {
                for (i, (name, ss)) in STAMP_SHAPES.iter().enumerate() {
                    if ui.add(egui::Button::image(self.icon(&format!("stamp{}", i), 32.0)).selected(self.st.stamp_shape == *ss).frame_when_inactive(false)).on_hover_text(*name).clicked() { pick = Some(*ss); }
                    if i % 6 == 5 { ui.end_row(); }
                }
            }); });
            if let Some(ss) = pick { self.st.stamp_shape = ss; apply!(move |o: &mut Obj, _s: &Style| { if let Kind::Stamp { shape, .. } = &mut o.kind { *shape = ss; } }); }
            ui::section(ui, tr("Style"), &p);
            let mut style = self.st.stamp_style;
            ui::seg(ui, &mut style, &[(StampStyle::Solid, tr("Solid")), (StampStyle::Ring, tr("Ring")), (StampStyle::Outline, tr("Outline"))]);
            ui::section(ui, tr("Numbering"), &p);
            let mut fmt = self.st.fmt;
            egui::ComboBox::from_id_salt("fmt").selected_text(i18n::vis(NUM_FORMATS.iter().find(|f| f.1 == fmt).map(|f| f.0).unwrap_or("1 2 3"))).show_ui(ui, |ui| { for (l, f) in NUM_FORMATS { ui.selectable_value(&mut fmt, *f, i18n::vis(l)); } });
            let mut size = self.st.stamp_size;
            let sc = ui::slider(ui, tr("Size"), &mut size, 16.0..=160.0);
            if style != self.st.stamp_style || fmt != self.st.fmt || sc {
                self.st.stamp_style = style; self.st.fmt = fmt; self.st.stamp_size = size;
                apply!(move |o: &mut Obj, _s: &Style| { if let Kind::Stamp { style: s2, fmt: f2, size: z, .. } = &mut o.kind { *s2 = style; *f2 = fmt; *z = size; } });
            }
            let sel_num = sel_obj.as_ref().and_then(|o| if let Kind::Stamp { num, .. } = o.kind { Some(num) } else { None });
            ui::row(ui, |ui| {
                if let Some(mut n) = sel_num {
                    ui.label(tr("This number"));
                    if ui.add(egui::DragValue::new(&mut n).range(1..=9999)).changed() { apply!(move |o: &mut Obj, _s: &Style| { if let Kind::Stamp { num, .. } = &mut o.kind { *num = n; } }); }
                } else if let Some(d) = self.docs.get_mut(self.active) {
                    ui.label(tr("Next number")); ui.add(egui::DragValue::new(&mut d.doc.next_num).range(1..=9999));
                }
            });
            ui::row(ui, |ui| {
                if ui.button(tr("Renumber all")).clicked() { self.renumber(); }
                if ui.button(tr("Restart at 1")).clicked() { if let Some(d) = self.cur() { d.doc.next_num = 1; } }
            });
        }
        if matches!(ctx_kind, "blur" | "pixelate") {
            let pix = ctx_kind == "pixelate";
            let mut v = if pix { self.st.pixel } else { self.st.blur };
            if ui::slider(ui, tr("Strength"), &mut v, 2.0..=50.0) {
                if pix { self.st.pixel = v } else { self.st.blur = v }
                apply!(move |o: &mut Obj, _s: &Style| { if let Kind::Blur { strength, .. } = &mut o.kind { *strength = v; } });
            }
        }
        if ctx_kind == "spotlight" {
            let mut d = self.st.spot_dim; let mut el = self.st.spot_ellipse;
            let c1 = ui::slider(ui, tr("Darkness"), &mut d, 0.1..=0.95);
            let c2 = ui::check(ui, &mut el, tr("Oval"));
            if c1 || c2 {
                self.st.spot_dim = d; self.st.spot_ellipse = el;
                if let Some(dv) = self.docs.get_mut(self.active) { for o in dv.doc.objs.iter_mut() { if let Kind::Spotlight { dim, .. } = &mut o.kind { *dim = d; } } dv.doc.touch(); }
                apply!(move |o: &mut Obj, _s: &Style| { if let Kind::Spotlight { ellipse, .. } = &mut o.kind { *ellipse = el; } });
            }
            ui::para(ui, "You can add several bright areas.", p.text2);
        }
        if let Some(Obj { id: oid, kind: Kind::Image { quad, rect, .. }, rot, .. }) = sel_obj.clone() {
            ui::section(ui, tr("Picture on top"), &p);
            let free = quad.is_some();
            let bw = ui.available_width().min(260.0);
            {
                if ui.add_enabled(!free && rot == 0.0, egui::Button::image_and_text(self.icon("toolCrop", 16.0), tr("Crop this picture")).min_size(vec2(bw, 30.0))).clicked() {
                    self.set_tool(Tool::Crop);
                    self.crop = Some(Rect::from_two_pos(rect.min, rect.max)); self.crop_obj = Some(oid);
                }
                let label = if free { tr("Back to rectangle") } else { tr("Stretch corners") };
                if ui.add(egui::Button::image_and_text(self.icon("toolPerspective", 16.0), label).selected(free).min_size(vec2(bw, 30.0))).clicked() {
                    let bb = sel_obj.as_ref().unwrap().bbox(None);
                    let c = bb.center();
                    apply!(move |o: &mut Obj, _s: &Style| {
                        if let Kind::Image { quad, rect, .. } = &mut o.kind {
                            if quad.is_some() { *rect = bb; *quad = None; }
                            else { let r = Rect::from_two_pos(rect.min, rect.max); *quad = Some([r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].map(|q| rotate_pt(q, c, o.rot))); o.rot = 0.0; }
                        }
                    });
                }
            }
            if free { ui::para(ui, "Drag each blue corner onto the part of the background it should cover. The picture turns see-through while you drag.", p.text2); }
            else if self.crop_obj.is_none() { ui::para(ui, "Crop the picture first if needed, then stretch its corners to fit.", p.text2); }
        }
        // rotation
        if sel_obj.as_ref().map(|o| o.can_rotate()).unwrap_or(false) {
            ui::section(ui, tr("Rotation"), &p);
            let mut r = sel_obj.as_ref().map(|o| o.rot).unwrap_or(0.0);
            let mut ch = false;
            ui::row(ui, |ui| {
                ch |= ui.add_sized([170.0, 22.0], egui::Slider::new(&mut r, -180.0..=180.0).show_value(false).step_by(1.0)).changed();
                ch |= ui.add(egui::DragValue::new(&mut r).range(-180.0..=180.0).suffix("°")).changed();
            });
            ui::row(ui, |ui| {
                if ui.add(egui::Button::image_and_text(self.icon("i_rotate", 14.0), "-90°")).clicked() { r -= 90.0; ch = true; }
                if ui.add(egui::Button::image_and_text(self.icon("i_rotate", 14.0), "+90°")).clicked() { r += 90.0; ch = true; }
                if ui.button(tr("Reset")).clicked() { r = 0.0; ch = true; }
            });
            if ch { let r = norm_deg(r); apply!(move |o: &mut Obj, _s: &Style| { o.rot = r; }); }
        }
        if matches!(ctx_kind, "arrow" | "shape" | "pen" | "text" | "stamp" | "image") {
            ui::section(ui, tr("Appearance"), &p);
            let mut op = self.st.opacity * 100.0;
            if ui::slider(ui, tr("Opacity"), &mut op, 10.0..=100.0) { self.st.opacity = op / 100.0; let v = op / 100.0; apply!(|o: &mut Obj, _s: &Style| { o.opacity = v; }); }
            let mut sh = self.st.shadow;
            if ui::check(ui, &mut sh, tr("Shadow")) { self.st.shadow = sh; apply!(|o: &mut Obj, _s: &Style| { o.shadow = sh; }); }
        }
        if ctx_kind == "crop" {
            if let Some(c) = self.crop { ui.label(format!("{:.0} × {:.0} px", c.width(), c.height())); }
            ui::row_wrapped(ui, |ui| {
                for (l, r) in [(tr("Square"), 1.0), ("4:3", 4.0 / 3.0), ("3:4", 0.75), ("16:9", 16.0 / 9.0), ("9:16", 9.0 / 16.0)] {
                    if ui.button(l).clicked() { if let Some(c) = self.crop { let w = c.width().min(c.height() * r); self.crop = Some(Rect::from_min_size(c.min, vec2(w, w / r))); } }
                }
            });
            ui.add_space(6.0);
            ui::row(ui, |ui| { if ui::primary(ui, tr("Apply (Enter)"), &p).clicked() { self.apply_crop(); } if ui::button(ui, tr("Cancel")).clicked() { self.set_tool(Tool::Select); } });
        }
        if ctx_kind == "perspective" {
            ui::para(ui, "Drag the 4 corners onto the edges of the paper, screen or board. The result is made straight.", p.text2);
            ui::row(ui, |ui| {
                if ui.button(tr("Auto detect")).clicked() { if let Some(d) = self.cur() { let f = d.doc.flatten(); if let Some(q) = ops::detect_quad(&f) { self.quad = Some(q); } else { self.say(tr("No clear edges found, drag the corners by hand").into()); } } }
                if ui.button(tr("Whole image")).clicked() { if let Some(d) = self.docs.get(self.active) { let (w, h) = (d.doc.w() as f32, d.doc.h() as f32); self.quad = Some([pos2(0.0, 0.0), pos2(w, 0.0), pos2(w, h), pos2(0.0, h)]); } }
            });
            ui.add_space(6.0);
            ui::row(ui, |ui| { if ui::primary(ui, tr("Apply (Enter)"), &p).clicked() { self.apply_perspective(); } if ui::button(ui, tr("Cancel")).clicked() { self.set_tool(Tool::Select); } });
        }
        if ctx_kind == "area" { self.area_panel(ui); }
        if ctx_kind == "rotateimg" { self.rotate_panel(ui); }
        if ctx_kind == "canvasedit" { self.canvas_panel(ui); }
        if ctx_kind == "eyedrop" { ui::para(ui, "Click anywhere on the image to take its colour. The colour code is also copied.", p.text2); }
        if ctx_kind == "removecolors" { self.color_removal_panel(ui); }
        if ctx_kind == "none" && self.sel.is_none() {
            ui.add_space(6.0);
            let item = |s: &Self, ui: &mut egui::Ui, icon: &str, t: &str| ui.add(egui::Button::image_and_text(s.icon(&format!("i_{}", icon), 18.0), t).min_size(vec2(ui.available_width(), 32.0)));
            if item(self, ui, "eraser", tr("Remove colours")).clicked() { self.set_tool(Tool::RemoveColors); }
            if item(self, ui, "resize", tr("Resize")).clicked() { self.open_resize(); }
            if item(self, ui, "canvas", tr("Canvas size")).clicked() { self.set_tool(Tool::Canvas); }
            if item(self, ui, "rotate", tr("Rotate by any angle")).clicked() { self.set_tool(Tool::Rotate); }
            if item(self, ui, "image", tr("Colours (black and white, grey...)")).clicked() { self.open_colors(); }
            if item(self, ui, "border", tr("Border")).clicked() { self.dialog = Dialog::Border; }
            if item(self, ui, "watermark", tr("Watermark")).clicked() { self.dialog = Dialog::Watermark; }
            if item(self, ui, "caption", tr("Caption")).clicked() { self.dialog = Dialog::Caption; }
            ui::section(ui, tr("Tips"), &p);
            ui::para(ui, "Pick a tool. Right-click returns to Select. Ctrl + wheel zooms, Space + drag moves the view.", p.text2);
        }
        if self.sel.is_some() {
            ui::section(ui, tr("Arrange"), &p);
            ui::row(ui, |ui| {
                if ui.button(tr("To front")).clicked() { self.reorder_sel(true); }
                if ui.button(tr("To back")).clicked() { self.reorder_sel(false); }
                if ui.button(tr("Duplicate")).clicked() { self.duplicate_sel(); }
            });
            ui::row(ui, |ui| { if ui.button(egui::RichText::new(tr("Delete")).color(p.danger)).clicked() { self.delete_sel(); } });
        }
    }
    fn color_removal_panel(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        ui::para(ui, "1. Click up to 16 colours on the image.\n2. Optional: drag a box to remove them only there.\n3. Press Apply.", p.text2);
        ui.add_space(6.0);
        let mut remove = None;
        if !self.crm.colors.is_empty() { ui.label(egui::RichText::new(i18n::trf("Colours to remove: {} of 16 (click one to take it off)", &[&self.crm.colors.len()])).color(p.text2)); }
        ui::row_wrapped(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (i, c) in self.crm.colors.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(32.0, 26.0), Sense::click());
                ui.painter().rect_filled(r, 6.0, rgba_c32(*c));
                ui.painter().rect_stroke(r, 6.0, Stroke::new(1.0_f32, p.border), StrokeKind::Inside);
                if resp.on_hover_text(tr("Delete")).clicked() { remove = Some(i); }
            }
            if self.crm.colors.is_empty() { ui.label(egui::RichText::new(tr("No colour picked yet")).color(p.text2)); }
        });
        if let Some(i) = remove { self.crm.colors.remove(i); self.crm.key = 0; }
        let mut t = self.crm.tol; let mut s = self.crm.soft;
        if ui::slider(ui, tr("Tolerance"), &mut t, 0.0..=60.0) { self.crm.tol = t; self.crm.key = 0; }
        if ui::slider(ui, tr("Soft edges"), &mut s, 0.0..=60.0) { self.crm.soft = s; self.crm.key = 0; }
        ui.label(match self.crm.region { Some(r) => i18n::trf("Area: {} x {} px", &[&(r.width().round()), &(r.height().round())]), None => tr("Area: whole image").into() });
        ui::row(ui, |ui| {
            if self.crm.region.is_some() && ui.button(tr("Whole image")).clicked() { self.crm.region = None; self.crm.key = 0; }
        });
        ui.add_space(6.0);
        ui::row(ui, |ui| {
            if ui.add_enabled(!self.crm.colors.is_empty(), egui::Button::new(egui::RichText::new(tr("Apply (Enter)")).color(Color32::WHITE)).fill(p.accent).min_size(vec2(90.0, 30.0))).clicked() { self.apply_color_removal(); }
            if ui::button(ui, tr("Cancel")).clicked() { self.set_tool(Tool::Select); }
        });
        ui::para(ui, "Removed areas become transparent. JPG and PDF show them as white.", p.text2);
    }

    // ------------------------------------------------------------------ new version from GitHub
    fn update_dialog(&mut self, ctx: &egui::Context, close: &mut bool) {
        use crate::update::UpState;
        let p = self.pal();
        let st = crate::update::state(&self.shared);
        let unsaved = self.docs.iter().any(|d| d.doc.dirty);
        egui::Window::new(egui::RichText::new(tr("Update Lamha")).font(ui::bold(15.5))).collapsible(false).resizable(false).pivot(Align2::CENTER_CENTER).default_pos(ui::spot(ctx, Align2::CENTER_CENTER, [0.0, 0.0])).constrain(true).min_width(420.0).show(ctx, |ui| ui::column(ui, |ui| {
            ui.set_width(420.0);
            match &st {
                UpState::Available(r) => {
                    ui.label(egui::RichText::new(i18n::trf("Version {} is available", &[&r.version])).font(ui::bold(16.0)).color(p.accent));
                    ui.label(egui::RichText::new(i18n::trf("You have version {}.", &[&crate::update::VERSION_LABEL])).color(p.text2));
                    if !r.notes.trim().is_empty() {
                        ui.add_space(4.0);
                        egui::Frame::new().fill(p.panel2).corner_radius(6).inner_margin(8).show(ui, |ui| { ui.set_width(400.0); egui::ScrollArea::vertical().max_height(150.0).show(ui, |ui| { ui.label(i18n::vis(r.notes.trim())); }); });
                    }
                    ui.add_space(4.0);
                    ui::para(ui, "Lamha downloads the new version from GitHub, replaces itself and starts again. Your settings stay as they are.", p.text2);
                    if crate::update::needs_admin() { ui::para(ui, "Lamha is installed in Program Files, so Windows will ask for permission to replace it.", p.text2); }
                    if r.exe_size > 0 { ui.label(egui::RichText::new(format!("{:.1} MB", r.exe_size as f64 / 1_048_576.0)).color(p.text2)); }
                    if unsaved { ui.label(egui::RichText::new(tr("Save or close your open images first.")).color(p.danger)); }
                    ui.add_space(6.0);
                    ui::row(ui, |ui| {
                        if ui.add_enabled(!unsaved, egui::Button::new(egui::RichText::new(tr("Update now")).color(Color32::WHITE)).fill(p.accent).min_size(vec2(110.0, 30.0))).clicked() { crate::update::install(&self.shared, r.clone()); }
                        if ui::cancel_key(ui, tr("Later")).clicked() { *close = true; }
                        if ui::button(ui, tr("Skip this version")).clicked() { let mut s = self.shared.settings.lock().unwrap(); s.skip_version = r.version.clone(); s.save(); *close = true; }
                    });
                    if ui.link(tr("See it on GitHub")).clicked() { platform::open_url(&r.page); }
                }
                UpState::Downloading { done, total } => {
                    ui.label(tr("Downloading the new version…"));
                    let f = if *total > 0 { *done as f32 / *total as f32 } else { 0.0 };
                    ui.add(egui::ProgressBar::new(f).desired_width(400.0).text(format!("{:.1} / {:.1} MB", *done as f64 / 1_048_576.0, *total as f64 / 1_048_576.0)));
                }
                UpState::Restarting => { ui.label(tr("Starting the new version…")); }
                UpState::Checking { .. } => { ui.label(tr("Checking…")); }
                UpState::UpToDate => {
                    ui.label(i18n::trf("You have the latest version ({})", &[&crate::update::VERSION_LABEL]));
                    if ui::button(ui, tr("Close")).clicked() { *close = true; }
                }
                UpState::Failed(e) => {
                    ui.label(egui::RichText::new(tr("The update did not work.")).color(p.danger));
                    ui.label(egui::RichText::new(e.as_str()).color(p.text2));
                    ui::row(ui, |ui| {
                        if ui::button(ui, tr("Try again")).clicked() { crate::update::check(&self.shared, true); }
                        if ui.link(tr("Download it from GitHub")).clicked() { platform::open_url(crate::update::PAGE); }
                        if ui::button(ui, tr("Close")).clicked() { *close = true; }
                    });
                }
                UpState::Idle => { *close = true; }
            }
        }));
        if matches!(st, UpState::Checking { .. } | UpState::Downloading { .. }) { ctx.request_repaint_after(Duration::from_millis(200)); }
    }

    // ------------------------------------------------------------------ window size, right mouse button
    fn track_window(&mut self, ctx: &egui::Context) {
        let (outer, inner, max, min) = ctx.input(|i| { let v = i.viewport(); (v.outer_rect, v.inner_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false)) });
        if min { return; }
        if let (Some(o), Some(r)) = (outer, inner) {
            if !max && r.width() > 100.0 { self.geom.x = o.min.x; self.geom.y = o.min.y; self.geom.w = r.width(); self.geom.h = r.height(); }
            self.geom.max = max; self.geom.known = true;
        }
        let g = self.geom; let (last, at) = self.geom_saved;
        let changed = g.max != last.max || (g.x - last.x).abs() > 1.0 || (g.y - last.y).abs() > 1.0 || (g.w - last.w).abs() > 1.0 || (g.h - last.h).abs() > 1.0;
        if changed && at.elapsed() > Duration::from_millis(1500) { g.save(); self.geom_saved = (g, Instant::now()); }
    }
    fn modal_tool(&self) -> bool { matches!(self.tool, Tool::Crop | Tool::Perspective | Tool::RemoveColors | Tool::Rotate | Tool::Canvas) || (self.tool == Tool::Area && self.area.is_some()) }
    fn right_single(&mut self, at: Pos2) {
        let mode = self.shared.settings.lock().unwrap().rb_click;
        match mode {
            0 => self.rmenu = Some(at),
            1 => { if self.tool != Tool::Select && !self.modal_tool() { self.set_tool(Tool::Select); } }
            _ => {}
        }
    }
    fn right_double(&mut self) {
        let name = self.shared.settings.lock().unwrap().rb_double.clone();
        if let Some((t, _, _)) = TOOLS.iter().find(|(t, _, _)| format!("{:?}", t) == name) { self.set_tool(*t); }
    }
    fn apply_current(&mut self) {
        match self.tool { Tool::Crop => self.apply_crop(), Tool::Perspective => self.apply_perspective(), Tool::Rotate => self.apply_rotate(), Tool::Canvas => self.apply_canvas(), Tool::RemoveColors => self.apply_color_removal(), Tool::Area => self.crop_area(), _ => {} }
    }
    /// Right-click menu: every tool, grouped
    fn tools_menu(&mut self, ctx: &egui::Context) {
        let Some(pos) = self.rmenu else { return };
        let mut close = false;
        let has = !self.docs.is_empty();
        let groups: [(&str, &[Tool]); 5] = [
            ("Select and view", &[Tool::Select, Tool::Area, Tool::Pan]),
            ("Draw and write", &[Tool::Arrow, Tool::Shape, Tool::Pen, Tool::Highlighter, Tool::Text, Tool::Stamp]),
            ("Hide and highlight", &[Tool::Blur, Tool::Pixelate, Tool::Spotlight]),
            ("Crop, rotate and size", &[Tool::Crop, Tool::Perspective, Tool::Rotate, Tool::Canvas]),
            ("Colours", &[Tool::Eyedrop, Tool::RemoveColors]),
        ];
        let mut open = true;
        let popup = egui::Popup::new(egui::Id::new("tools_menu"), ctx.clone(), egui::PopupAnchor::Position(pos), egui::LayerId::new(egui::Order::Foreground, egui::Id::new("tools_menu_parent")))
            .kind(egui::PopupKind::Menu).open_bool(&mut open).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        popup.show(|ui| {
            {

                ui.set_min_width(220.0);
                let p = self.pal();
                if self.modal_tool() {
                    if ui.add(egui::Button::new(egui::RichText::new(tr("Apply (Enter)")).strong().color(p.accent)).frame_when_inactive(false).min_size(vec2(210.0, 26.0))).clicked() { self.apply_current(); close = true; }
                    if ui.add(egui::Button::new(tr("Cancel")).frame_when_inactive(false).min_size(vec2(210.0, 26.0))).clicked() { self.set_tool(Tool::Select); close = true; }
                    ui.separator();
                }
                for (g, tools) in groups.iter() {
                    let icon = self.icon(&format!("tool{:?}", tools[0]), 16.0);
                    let (r, _) = egui::containers::menu::SubMenuButton::from_button(egui::Button::image_and_text(icon, tr(g)).right_text("   ").frame_when_inactive(false).min_size(vec2(210.0, 26.0))).ui(ui, |ui| {
                        ui.set_min_width(220.0);
                        for t in tools.iter() {
                            let (name, key) = TOOLS.iter().find(|(x, _, _)| x == t).map(|(_, n, k)| (*n, *k)).unwrap_or(("", ""));
                            let b = egui::Button::image_and_text(self.icon(&format!("tool{:?}", t), 16.0), tr(name)).right_text(egui::RichText::new(key).color(p.text2).size(12.0)).selected(self.tool == *t).frame_when_inactive(false).min_size(vec2(210.0, 26.0));
                            if ui.add_enabled(has, b).clicked() { self.set_tool(*t); close = true; ui.close(); }
                        }
                    });
                    let c = pos2(r.rect.right() - 10.0, r.rect.center().y);
                    ui.painter().add(egui::Shape::convex_polygon(vec![c + vec2(-2.5, -4.0), c + vec2(2.5, 0.0), c + vec2(-2.5, 4.0)], p.text2, Stroke::NONE));
                }
                ui.separator();
                let it = |this: &Self, ui: &mut egui::Ui, icon: &str, t: &str, k: &str, en: bool| ui.add_enabled(en, egui::Button::image_and_text(this.icon(&format!("i_{}", icon), 16.0), t).right_text(egui::RichText::new(k).color(p.text2).size(12.0)).frame_when_inactive(false).min_size(vec2(210.0, 26.0))).clicked();
                if self.sel.is_some() {
                    if it(self, ui, "copy", tr("Duplicate"), "Ctrl+D", true) { self.duplicate_sel(); close = true; }
                    if it(self, ui, "eraser", tr("Delete"), "Delete", true) { self.delete_sel(); close = true; }
                    ui.separator();
                }
                let (cu, cr) = self.docs.get(self.active).map(|d| (d.doc.can_undo(), d.doc.can_redo())).unwrap_or((false, false));
                if it(self, ui, "undo", tr("Undo"), "Ctrl+Z", cu) { self.undo(); close = true; }
                if it(self, ui, "redo", tr("Redo"), "Ctrl+Y", cr) { self.redo(); close = true; }
                if it(self, ui, "copy", tr("Copy"), "Ctrl+C", has) { if self.area.is_some() { self.copy_area(); } else { self.copy_image(); } close = true; }
                if it(self, ui, "paste", tr("Paste"), "Ctrl+V", true) { self.paste(); close = true; }
            }
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) { close = true; }
        if close || !open { self.rmenu = None; }
    }

    // ------------------------------------------------------------------ rotate the whole image, canvas by hand
    fn apply_rotate(&mut self) {
        let (deg, crop, fill) = (self.rot_deg, self.rot_crop, self.d_pad_color);
        if deg.abs() < 0.001 { self.set_tool(Tool::Select); return; }
        if let Some(d) = self.cur() { let flat = d.doc.flatten(); let out = ops::rotate_any(&flat, deg, fill, crop); d.doc.replace_flat(out); d.fit_pending = true; }
        self.set_tool(Tool::Select);
    }
    fn rotate_panel(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        ui::para(ui, "Drag on the image to turn it, or type the angle. The grid helps you line things up.", p.text2);
        let mut a = self.rot_deg;
        ui::row(ui, |ui| { ui.label(tr("Angle")); if ui.add(egui::DragValue::new(&mut a).range(-180.0..=180.0).speed(0.2).max_decimals(1).suffix("°")).changed() { self.rot_deg = a; } });
        let mut a2 = self.rot_deg;
        if ui.add_sized([ui.available_width().min(260.0), 22.0], egui::Slider::new(&mut a2, -180.0..=180.0).show_value(false)).changed() { self.rot_deg = (a2 * 10.0).round() / 10.0; }
        ui::row_wrapped(ui, |ui| {
            for (l, v) in [("-90°", -90.0f32), ("-1°", -1.0), ("+1°", 1.0), ("+90°", 90.0), ("180°", 180.0)] {
                if ui.button(l).clicked() { let mut d = if v == 180.0 { self.rot_deg + 180.0 } else { self.rot_deg + v }; while d > 180.0 { d -= 360.0; } while d <= -180.0 { d += 360.0; } self.rot_deg = d; }
            }
            if ui.button(tr("Reset")).clicked() { self.rot_deg = 0.0; }
        });
        ui.add_space(4.0);
        ui::check(ui, &mut self.rot_crop, tr("Cut off the empty corners"));
        if !self.rot_crop {
            ui.label(tr("Corners"));
            ui::row_wrapped(ui, |ui| {
                if ui.add(egui::Button::new(tr("White")).selected(self.d_pad_color == Some(Rgba::WHITE))).clicked() { self.d_pad_color = Some(Rgba::WHITE); }
                if ui.add(egui::Button::new(tr("Black")).selected(self.d_pad_color == Some(Rgba::BLACK))).clicked() { self.d_pad_color = Some(Rgba::BLACK); }
                if ui.add(egui::Button::new(tr("Transparent")).selected(self.d_pad_color.is_none())).clicked() { self.d_pad_color = None; }
            });
        }
        ui.add_space(6.0);
        ui::row(ui, |ui| { if ui::primary(ui, tr("Apply (Enter)"), &p).clicked() { self.apply_rotate(); } if ui::button(ui, tr("Cancel")).clicked() { self.set_tool(Tool::Select); } });
    }
    fn apply_canvas(&mut self) {
        let Some(cv) = self.canv else { return };
        let r = Rect::from_min_max(cv.min.round(), cv.max.round());
        if r.width() < 1.0 || r.height() < 1.0 { return; }
        let color = self.d_pad_color;
        if let Some(d) = self.cur() { d.doc.canvas(r.width() as u32, r.height() as u32, -r.min.x as i64, -r.min.y as i64, color); d.fit_pending = true; }
        self.set_tool(Tool::Select);
    }
    /// Pixels, centimetres or percent for the canvas numbers (centimetres need the dots per inch)
    fn unit_row(&mut self, ui: &mut egui::Ui) {
        ui::row(ui, |ui| {
            ui.label(tr("Units"));
            ui::seg(ui, &mut self.cv_unit, &[(0u8, "px"), (1u8, "cm"), (2u8, "%")]);
        });
        if self.cv_unit == 1 {
            ui::row_wrapped(ui, |ui| {
                ui.label(tr("Resolution"));
                ui.add(egui::DragValue::new(&mut self.cv_dpi).range(30.0..=1200.0).speed(1.0).max_decimals(0).suffix(" dpi")).on_hover_text(tr("How many image pixels make one inch (2.54 cm). Screenshots are usually 96, printing usually 300."));
                for d in [96.0, 150.0, 300.0] { if ui.add(egui::Button::new(format!("{}", d)).selected(self.cv_dpi == d).small()).clicked() { self.cv_dpi = d; } }
            });
        }
    }
    fn canvas_panel(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        let Some(cv) = self.canv else { return };
        ui::para(ui, "Drag the blue edges in to cut off what you don't need, or out to add space. Drag inside the frame to move it.", p.text2);
        let (mut w, mut h) = (cv.width().round() as u32, cv.height().round() as u32);
        let (w0, h0) = self.docs.get(self.active).map(|d| (d.doc.w(), d.doc.h())).unwrap_or((1, 1));
        self.unit_row(ui);
        let (unit, dpi) = (self.cv_unit, self.cv_dpi);
        let mut ch = false;
        ui::row(ui, |ui| { ui.label(tr("Width")); ch |= size_field(ui, &mut w, unit, dpi, w0, 1, 30000); });
        ui::row(ui, |ui| { ui.label(tr("Height")); ch |= size_field(ui, &mut h, unit, dpi, h0, 1, 30000); });
        if unit != 0 { ui.label(egui::RichText::new(format!("{} × {} px", w, h)).color(p.text2)); }
        if ch { self.canv = Some(Rect::from_min_size(cv.min, vec2(w as f32, h as f32))); }
        ui.label(tr("New space"));
        ui::row_wrapped(ui, |ui| {
            if ui.add(egui::Button::new(tr("White")).selected(self.d_pad_color == Some(Rgba::WHITE))).clicked() { self.d_pad_color = Some(Rgba::WHITE); }
            if ui.add(egui::Button::new(tr("Black")).selected(self.d_pad_color == Some(Rgba::BLACK))).clicked() { self.d_pad_color = Some(Rgba::BLACK); }
            if ui.add(egui::Button::new(tr("Transparent")).selected(self.d_pad_color.is_none())).clicked() { self.d_pad_color = None; }
        });
        ui.add_space(4.0);
        let bw = ui.available_width().min(260.0);
        if ui.add(egui::Button::image_and_text(self.icon("toolCrop", 16.0), tr("Cut off the plain edges")).min_size(vec2(bw, 30.0))).clicked() {
            if let Some(d) = self.docs.get_mut(self.active) { let flat = d.doc.flatten(); match ops::trim_bounds(&flat, 12) { Some(r) => self.canv = Some(r), None => self.say(tr("No plain edges to cut off").into()) } }
        }
        if ui.add(egui::Button::new(tr("Back to the image size")).min_size(vec2(bw, 30.0))).clicked() { if let Some(d) = self.docs.get(self.active) { self.canv = Some(Rect::from_min_size(Pos2::ZERO, d.doc.size())); } }
        if ui.add(egui::Button::new(tr("Exact numbers...")).min_size(vec2(bw, 30.0))).clicked() { self.set_tool(Tool::Select); self.open_canvas(); }
        ui.add_space(6.0);
        ui::row(ui, |ui| { if ui::primary(ui, tr("Apply (Enter)"), &p).clicked() { self.apply_canvas(); } if ui::button(ui, tr("Cancel")).clicked() { self.set_tool(Tool::Select); } });
    }

    // ------------------------------------------------------------------ area selection
    fn area_px(&self) -> Option<(u32, u32, u32, u32)> {
        let a = self.area?; let d = self.docs.get(self.active)?;
        let (w, h) = (d.doc.w(), d.doc.h());
        let x0 = (a.min.x.max(0.0).round() as u32).min(w.saturating_sub(1)); let y0 = (a.min.y.max(0.0).round() as u32).min(h.saturating_sub(1));
        let x1 = (a.max.x.round().max(0.0) as u32).min(w); let y1 = (a.max.y.round().max(0.0) as u32).min(h);
        if x1 <= x0 + 1 || y1 <= y0 + 1 { return None; }
        Some((x0, y0, x1 - x0, y1 - y0))
    }
    fn copy_area(&mut self) -> bool {
        let Some((x, y, w, h)) = self.area_px() else { return false };
        let Some(dv) = self.docs.get_mut(self.active) else { return false };
        let flat = dv.doc.flatten();
        let img = image::imageops::crop_imm(&flat, x, y, w, h).to_image();
        let data = arboard::ImageData { width: w as usize, height: h as usize, bytes: std::borrow::Cow::Owned(img.into_raw()) };
        if self.clipboard.is_none() { self.clipboard = arboard::Clipboard::new().ok(); }
        match self.clipboard.as_mut().map(|c| c.set_image(data)) {
            Some(Ok(())) => { self.say(tr("The selected part was copied").into()); true }
            Some(Err(e)) => { self.say(i18n::trf("Copy failed: {}", &[&e])); false }
            None => { self.say(tr("Clipboard is not available").into()); false }
        }
    }
    fn clear_area(&mut self) {
        let Some((x, y, w, h)) = self.area_px() else { return };
        let clear = self.area_clear;
        if let Some(dv) = self.docs.get_mut(self.active) { let out = ops::fill_hole(&dv.doc.base, x, y, w, h, clear); dv.doc.checkpoint(); if let Some(r) = tiny_skia::IntRect::from_xywh(x as i32, y as i32, w, h) { dv.doc.set_base_region(out, r); } else { dv.doc.set_base(out); } }
    }
    fn cut_area(&mut self) { if self.copy_area() { self.clear_area(); } }
    fn crop_area(&mut self) {
        let Some((x, y, w, h)) = self.area_px() else { return };
        if let Some(d) = self.cur() { d.doc.crop_to(Rect::from_min_size(pos2(x as f32, y as f32), vec2(w as f32, h as f32))); d.fit_pending = true; }
        self.area = None;
    }
    /// Turn the selected pixels into a piece on top that can be dragged anywhere
    fn lift_area(&mut self, keep_original: bool) {
        let Some((x, y, w, h)) = self.area_px() else { return };
        let id = self.new_id();
        let clear = self.area_clear;
        let Some(dv) = self.docs.get_mut(self.active) else { return };
        let piece = image::imageops::crop_imm(&*dv.doc.base, x, y, w, h).to_image();
        dv.doc.checkpoint();
        if !keep_original { let out = ops::fill_hole(&dv.doc.base, x, y, w, h, clear); if let Some(r) = tiny_skia::IntRect::from_xywh(x as i32, y as i32, w, h) { dv.doc.set_base_region(out, r); } else { dv.doc.set_base(out); } }
        dv.doc.objs.push(Obj { id, kind: Kind::Image { img: Arc::new(piece), rect: Rect::from_min_size(pos2(x as f32, y as f32), vec2(w as f32, h as f32)), quad: None }, color: Rgba::BLACK, width: 0.0, dashed: false, shadow: false, opacity: 1.0, rot: 0.0 });
        dv.doc.touch();
        self.set_tool(Tool::Select);
        self.sel = Some(id);
    }
    fn area_panel(&mut self, ui: &mut egui::Ui) {
        let p = self.pal();
        let Some(a) = self.area else { ui::para(ui, "Drag on the image to select the part you want. Ctrl+A selects the whole image.", p.text2); return; };
        ui.label(format!("{:.0} × {:.0} px", a.width(), a.height()));
        ui.add_space(4.0);
        let bw = ui.available_width().min(260.0);
        let big = |ui: &mut egui::Ui, icon: egui::Image<'static>, t: &str| ui.add(egui::Button::image_and_text(icon, t).min_size(vec2(bw, 30.0))).clicked();
        if big(ui, self.icon("toolCrop", 16.0), tr("Crop to the selection (Enter)")) { self.crop_area(); return; }
        if big(ui, self.icon("i_copy", 16.0), tr("Copy the selection (Ctrl+C)")) { self.copy_area(); }
        if big(ui, self.icon("toolArea", 16.0), tr("Cut the selection (Ctrl+X)")) { self.cut_area(); }
        if big(ui, self.icon("toolSelect", 16.0), tr("Make a movable copy")) { self.lift_area(true); return; }
        if big(ui, self.icon("toolRemoveColors", 16.0), tr("Clear the selection (Delete)")) { self.clear_area(); }
        ui.add_space(4.0);
        ui::check(ui, &mut self.area_clear, tr("Leave the empty spot see-through"));
        ui::para(ui, "To move it, drag from inside the selection. Hold Ctrl while you start dragging to move a copy and keep the original.", p.text2);
        if !self.area_clear { ui::para(ui, "The empty spot is filled with the colour around it.", p.text2); }
    }

    // ------------------------------------------------------------------ apply operations
    fn apply_crop(&mut self) {
        let Some(c) = self.crop else { return };
        if let Some(oid) = self.crop_obj.take() {
            // crop the picture on top: cut its own pixels and keep it where it was
            if let Some(dv) = self.docs.get_mut(self.active) {
                let cur = dv.doc.objs.iter().find(|o| o.id == oid).cloned();
                if let Some(Obj { kind: Kind::Image { img, rect, quad: None }, .. }) = cur {
                    let rect = Rect::from_two_pos(rect.min, rect.max);
                    let r = c.intersect(rect);
                    if r.width() >= 2.0 && r.height() >= 2.0 {
                        let (sx, sy) = (img.width() as f32 / rect.width(), img.height() as f32 / rect.height());
                        let x0 = (((r.min.x - rect.min.x) * sx).round() as u32).min(img.width() - 1);
                        let y0 = (((r.min.y - rect.min.y) * sy).round() as u32).min(img.height() - 1);
                        let w = ((r.width() * sx).round() as u32).clamp(1, img.width() - x0);
                        let h = ((r.height() * sy).round() as u32).clamp(1, img.height() - y0);
                        let cut = image::imageops::crop_imm(&*img, x0, y0, w, h).to_image();
                        dv.doc.checkpoint();
                        if let Some(o) = dv.doc.objs.iter_mut().find(|o| o.id == oid) { if let Kind::Image { img, rect: rr, .. } = &mut o.kind { *img = Arc::new(cut); *rr = r; } }
                        dv.doc.touch();
                    }
                }
            }
            self.crop = None; self.tool = Tool::Select; self.sel = Some(oid);
            return;
        }
        let r = Rect::from_min_max(c.min.round(), c.max.round());
        if r.width() < 2.0 || r.height() < 2.0 { return; }
        if let Some(d) = self.cur() { d.doc.crop_to(r); d.fit_pending = true; }
        self.crop = None; self.tool = Tool::Select;
    }
    fn apply_perspective(&mut self) {
        let Some(q) = self.quad else { return };
        if let Some(d) = self.cur() { let flat = d.doc.flatten(); let out = ops::warp_perspective(&flat, &q); d.doc.replace_flat(out); d.fit_pending = true; }
        self.quad = None; self.tool = Tool::Select; self.sel = None;
    }
    fn apply_color_removal(&mut self) {
        if self.crm.colors.is_empty() { return; }
        let (region, colors, t, s) = (self.crm.region, self.crm.colors.clone(), self.crm.tol, self.crm.soft);
        if let Some(d) = self.cur() { let out = ops::remove_colors(&d.doc.base, region, &colors, t, s); d.doc.checkpoint(); d.doc.set_base(out); }
        self.crm = ColorRm { tol: t, soft: s, ..Default::default() };
        self.tool = Tool::Select;
        self.say(tr("Colours removed").into());
    }

    // ------------------------------------------------------------------ canvas
    fn canvas(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let avail = ui.available_rect_before_wrap();
        // with a window open on top, the picture only shows: no clicks or drags reach it
        let sense = if self.dialog != Dialog::None { Sense::hover() } else { Sense::click_and_drag() };
        let (rect, resp) = ui.allocate_exact_size(avail.size(), sense);
        let ai = self.active;
        // fit
        {
            let dv = &mut self.docs[ai];
            if dv.fit_pending {
                dv.fit_pending = false;
                let s = dv.doc.size();
                dv.zoom = ((rect.width() - 60.0) / s.x).min((rect.height() - 60.0) / s.y).min(1.0).max(0.02);
                dv.pan = Vec2::ZERO;
            }
        }
        // zoom and scroll
        if resp.hovered() {
            let (scroll, zoom_d, ctrl, shift, hover) = ctx.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers.command, i.modifiers.shift, i.pointer.hover_pos()));
            // a window is open on top: the picture does not move or zoom
            let (scroll, zoom_d, hover) = if self.dialog != Dialog::None { (Vec2::ZERO, 1.0, None) } else { (scroll, zoom_d, hover) };
            let dv = &mut self.docs[ai];
            if zoom_d != 1.0 || (ctrl && scroll.y != 0.0) {
                let k = if zoom_d != 1.0 { zoom_d } else { (scroll.y / 400.0).exp() };
                let old = dv.zoom; dv.zoom = (dv.zoom * k).clamp(0.02, 16.0);
                if let Some(h) = hover { let c = rect.center() + dv.pan; let rel = h - c; dv.pan += rel - rel * (dv.zoom / old); }
            } else if scroll != Vec2::ZERO {
                dv.pan += if shift { vec2(scroll.y, scroll.x) } else { scroll };
            }
        }
        let (zoom, pan, size) = { let d = &self.docs[ai]; (d.zoom, d.pan, d.doc.size()) };
        let img_rect = Rect::from_center_size(rect.center() + pan, size * zoom);
        let to_doc = |p: Pos2| pos2((p.x - img_rect.min.x) / zoom, (p.y - img_rect.min.y) / zoom);
        let to_scr = |p: Pos2| pos2(img_rect.min.x + p.x * zoom, img_rect.min.y + p.y * zoom);
        self.hover_doc = resp.hover_pos().map(to_doc);

        // ---- compose & upload
        let preview_key = if self.tool == Tool::RemoveColors && !self.crm.colors.is_empty() { self.update_crm_preview() }
            else if self.dialog == Dialog::Colors { self.update_cm_preview() } else { 0 };
        let rev = self.docs[ai].doc.rev;
        // While one object is moved or resized, the rest of the picture stays as it is: draw that rest once,
        // and only the moving object again on each mouse move. (Blur, pixelate and spotlight change what lies
        // under them, so they still redraw everything.)
        let moving = match (&self.drag, self.sel) {
            (Some(Drag::Move { .. }) | Some(Drag::Handle { .. }), Some(id)) => Some(id),
            (Some(Drag::New { id, .. }), _) => Some(*id),
            _ => None,
        }.filter(|id| self.obj(*id).map(|o| !matches!(o.kind, Kind::Blur { .. } | Kind::Spotlight { .. })).unwrap_or(false))
         .filter(|_| preview_key == 0);
        match (moving, self.live) {
            (Some(id), Some((lid, _))) if lid == id => {}
            (Some(id), _) => { self.live = Some((id, rev)); self.live_tex = None; self.live_shift = Vec2::ZERO; }
            (None, _) => { self.live = None; self.live_tex = None; }
        }
        let key = match self.live { Some((id, r0)) => (ai, u64::MAX - id, r0 ^ 0x8000_0000_0000_0000), None => (ai, rev, preview_key) };
        // a full redraw that ran on another thread has finished
        if let Some((_, rx)) = &self.job {
            match rx.try_recv() {
                Ok(d) => {
                    self.drawn = Some(d); self.job = None; self.tiles_dirty = true;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => { self.job = None; }
                Err(_) => { ctx.request_repaint_after(Duration::from_millis(30)); }
            }
        }
        let (iw, ih) = { let s = self.docs[ai].doc.size(); (s.x as u32, s.y as u32) };
        let want_k = crate::view::shrink_steps(iw, ih, zoom * ctx.pixels_per_point());
        let tile = (ctx.input(|i| i.max_texture_side) as u32).clamp(512, 2048);
        let opts = if zoom > 2.0 { TextureOptions::NEAREST } else { TextureOptions::LINEAR };
        if self.tex_key != key || self.tiles.is_empty() || self.tiles_dirty || self.view_k != want_k {
            let t_start = Instant::now();
            let hide = self.live.map(|(id, _)| id);
            let big = (iw as u64 * ih as u64) > 6_000_000;
            // the image shown: the document's own, or the preview of a change not applied yet
            let pv = if preview_key == 0 { None } else if self.dialog == Dialog::Colors { self.cm_preview.as_ref().map(|(_, p)| p.clone()) } else { self.crm.preview.clone() };
            let img: Arc<RgbaImage> = pv.unwrap_or_else(|| self.docs[ai].doc.base.clone());
            let visible: Vec<Obj> = self.docs[ai].doc.objs.iter().filter(|o| Some(o.id) != hide).cloned().collect();
            let mut relayout = self.tiles_dirty || self.tiles.is_empty() || self.view_k != want_k;
            let mut waiting = false;
            let edit = if preview_key == 0 { self.docs[ai].doc.base_edit } else { None };
            let plan = crate::view::plan(self.drawn.as_ref(), ai, &img, edit, &visible);
            match plan {
                crate::view::Plan::Nothing => {}
                crate::view::Plan::Area(r) => {
                    if let Some(d) = self.drawn.as_mut() { crate::view::area(d, &img, &visible, r); }
                    if !relayout {
                        // send only the changed part of each tile it touches (tiles not made yet are made from the new picture later)
                        let b = 1i32 << self.view_k;
                        if let Some(d) = &self.drawn {
                            for (idx, tp) in self.tile_px.iter().enumerate() {
                                let Some((Some(t), _)) = self.tiles.get_mut(idx) else { continue };
                                let img_r = tiny_skia::IntRect::from_xywh(tp.x() * b, tp.y() * b, tp.width() * b as u32, tp.height() * b as u32);
                                let Some(inter) = img_r.and_then(|t| t.intersect(&r)) else { continue };
                                let (px, w, h, sx, sy) = d.shrink(self.view_k, inter);
                                if w == 0 || h == 0 { continue; }
                                let ci = ColorImage::from_rgba_premultiplied([w as usize, h as usize], &px);
                                t.set_partial([(sx as i32 - tp.x()).max(0) as usize, (sy as i32 - tp.y()).max(0) as usize], ci, opts);
                            }
                        }
                    }
                }
                crate::view::Plan::Full => {
                    // a big image with items on it is drawn on another thread; with no items there is nothing to draw
                    if big && !visible.is_empty() {
                        // drawn on another thread: the window keeps working, and the new picture shows when it is ready
                        if self.job.as_ref().map(|(k, _)| *k != key).unwrap_or(true) {
                            let (tx, rx) = std::sync::mpsc::channel();
                            let c2 = ctx.clone();
                            let vis = visible.clone(); let b2 = img.clone();
                            std::thread::spawn(move || { let d = crate::view::full(ai, b2, vis); let _ = tx.send(d); c2.request_repaint(); });
                            self.job = Some((key, rx));
                        }
                        // another picture's tiles must not stay on screen meanwhile
                        // the same picture (even with its image changed): the old tiles stay on screen until the new ones are ready
                        let same = self.drawn.as_ref().map(|d| d.doc == ai && d.width() == iw && d.height() == ih).unwrap_or(false);
                        if !same { self.tiles.clear(); self.tile_px.clear(); }
                        waiting = true;
                        relayout = false;
                    } else {
                        self.drawn = Some(crate::view::full(ai, img.clone(), visible.clone()));
                        relayout = true;
                    }
                }
            }
            if relayout && self.drawn.is_some() {
                // cut the (maybe halved) picture into tiles; their textures are made as they come into view
                let k = want_k; let b = 1u32 << k;
                let (sw, sh) = (iw.div_ceil(b), ih.div_ceil(b));
                let mut new_tiles = Vec::new(); let mut new_px = Vec::new();
                let mut ty = 0;
                while ty < sh {
                    let th = tile.min(sh - ty); let mut tx = 0;
                    while tx < sw {
                        let tw = tile.min(sw - tx);
                        let r = Rect::from_min_max(pos2((tx * b) as f32, (ty * b) as f32), pos2(((tx + tw) * b).min(iw) as f32, ((ty + th) * b).min(ih) as f32));
                        new_tiles.push((None, r));
                        new_px.push(tiny_skia::IntRect::from_xywh(tx as i32, ty as i32, tw, th).unwrap());
                        tx += tw;
                    }
                    ty += th;
                }
                self.tiles = new_tiles; self.tile_px = new_px; self.view_k = k; self.tiles_dirty = false;
            }
            if !waiting { self.tex_key = key; }
            let ms = t_start.elapsed().as_millis();
            if ms > 120 || std::env::var_os("LAMHA_PERF").is_some() { crate::log(&format!("redraw of {}x{} took {} ms (shown halved {} times)", iw, ih, ms, self.view_k)); }
        }
        // make the textures of the tiles that are in view (all of them while the picture is being turned)
        if let Some(d) = &self.drawn {
            let t0 = Instant::now();
            let all = self.tool == Tool::Rotate;
            let b = 1i32 << self.view_k;
            let mut made = 0;
            for (idx, (t, r)) in self.tiles.iter_mut().enumerate() {
                if t.is_some() { continue; }
                let sr = Rect::from_min_max(to_scr(r.min), to_scr(r.max));
                if !all && !sr.intersects(rect) { continue; }
                let Some(tp) = self.tile_px.get(idx) else { continue };
                let Some(src) = tiny_skia::IntRect::from_xywh(tp.x() * b, tp.y() * b, (tp.width() * b as u32).min(iw - (tp.x() * b) as u32), (tp.height() * b as u32).min(ih - (tp.y() * b) as u32)) else { continue };
                let (px, w, h, _, _) = d.shrink(self.view_k, src);
                let ci = ColorImage::from_rgba_premultiplied([w as usize, h as usize], &px);
                *t = Some(ctx.load_texture(format!("doc{}", idx), ci, opts));
                made += 1;
            }
            if made > 0 && std::env::var_os("LAMHA_PERF").is_some() { crate::log(&format!("made {} tiles in {} ms", made, t0.elapsed().as_millis())); }
        } else if self.job.is_some() {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, tr("Preparing the picture…"), FontId::proportional(15.0), Color32::from_gray(150));
        }
        let painter = ui.painter_at(rect);
        // soft shadow and checkerboard behind transparent images
        painter.rect_filled(img_rect.translate(vec2(0.0, 3.0)).expand(2.0), 3.0, Color32::from_black_alpha(if self.dark { 90 } else { 35 }));
        painter.rect_filled(img_rect, 0.0, Color32::from_rgb(204, 204, 204));
        let cell = 12.0;
        let vis = img_rect.intersect(rect);
        if vis.width() > 0.0 && vis.height() > 0.0 && vis.width() * vis.height() / (cell * cell) < 40000.0 {
            let x0 = ((vis.min.x - img_rect.min.x) / cell).floor() as i32; let y0 = ((vis.min.y - img_rect.min.y) / cell).floor() as i32;
            let x1 = ((vis.max.x - img_rect.min.x) / cell).ceil() as i32; let y1 = ((vis.max.y - img_rect.min.y) / cell).ceil() as i32;
            for y in y0..y1 { for x in x0..x1 { if (x + y) % 2 == 0 {
                let r = Rect::from_min_size(img_rect.min + vec2(x as f32 * cell, y as f32 * cell), Vec2::splat(cell)).intersect(img_rect);
                painter.rect_filled(r, 0.0, Color32::from_rgb(238, 238, 238));
            } } }
        }
        let turning = self.tool == Tool::Rotate && self.rot_deg.abs() > 0.001;
        if turning {
            // the picture turned on screen; the real turn happens on Apply
            painter.rect_filled(img_rect.expand(3.0), 0.0, if self.dark { Color32::from_rgb(40, 43, 48) } else { Color32::from_rgb(226, 229, 234) });
            let c = img_rect.center(); let (sn, cs) = self.rot_deg.to_radians().sin_cos();
            let rotp = |q: Pos2| { let v = q - c; c + vec2(v.x * cs - v.y * sn, v.x * sn + v.y * cs) };
            for (t, r) in &self.tiles {
                let Some(t) = t else { continue };
                let sr = Rect::from_min_max(to_scr(r.min), to_scr(r.max));
                let mut m = egui::Mesh::with_texture(t.id());
                for (q, uv) in [(sr.left_top(), pos2(0.0, 0.0)), (sr.right_top(), pos2(1.0, 0.0)), (sr.right_bottom(), pos2(1.0, 1.0)), (sr.left_bottom(), pos2(0.0, 1.0))] {
                    m.vertices.push(egui::epaint::Vertex { pos: rotp(q), uv, color: Color32::WHITE });
                }
                m.add_triangle(0, 1, 2); m.add_triangle(0, 2, 3);
                painter.add(egui::Shape::mesh(m));
            }
            let (w, h) = (img_rect.width(), img_rect.height());
            let (nw, nh) = if self.rot_crop { ops::rotated_inner_size(w, h, self.rot_deg) } else { (w * cs.abs() + h * sn.abs(), w * sn.abs() + h * cs.abs()) };
            painter.rect_stroke(Rect::from_center_size(c, vec2(nw, nh)), 0.0, Stroke::new(2.0_f32, Color32::from_rgb(61, 139, 255)), StrokeKind::Outside);
        } else {
            for (t, r) in &self.tiles {
                let Some(t) = t else { continue };
                let sr = Rect::from_min_max(to_scr(r.min), to_scr(r.max));
                if sr.intersects(rect) { painter.image(t.id(), sr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
            }
            // the object being moved, drawn on its own small layer
            if let Some((id, _)) = self.live {
                let size = self.docs[ai].doc.size();
                // Only moved (not resized or turned) since its picture was made: the same picture is simply
                // shown further along, with no drawing at all. That keeps a big piece smooth to drag.
                let moving_only = matches!(self.drag, Some(Drag::Move { .. }));
                let reuse = moving_only && matches!(&self.live_tex, Some((_, _, _, true)));
                if !reuse {
                    if let Some(o) = self.obj(id).cloned() {
                        let scale = (zoom * ctx.pixels_per_point() * 1.25).min(1.0);
                        let max_side = ctx.input(|i| i.max_texture_side).min(8192) as f32;
                        match live_layer(&o, size.x, size.y, scale, max_side, moving_only) {
                            Some((pm, r, whole)) => {
                                let ci = ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
                                let opts = if zoom > 2.0 { TextureOptions::NEAREST } else { TextureOptions::LINEAR };
                                let tex = match self.live_tex.take() { Some((mut t, ..)) => { t.set(ci, opts); t } None => ctx.load_texture("live", ci, opts) };
                                self.live_tex = Some((tex, r, self.live_shift, whole));
                            }
                            None => self.live_tex = None,
                        }
                    }
                }
                if let Some((t, r, at, _)) = &self.live_tex {
                    let r = r.translate(self.live_shift - *at);
                    painter.with_clip_rect(img_rect.intersect(painter.clip_rect())).image(t.id(), Rect::from_min_max(to_scr(r.min), to_scr(r.max)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
            }
        }
        if self.tool == Tool::Rotate {
            // straight lines to line things up against
            let g = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(61, 139, 255, 110));
            let step = 48.0;
            let mut x = rect.min.x + (img_rect.center().x - rect.min.x) % step; while x < rect.max.x { painter.vline(x, rect.y_range(), g); x += step; }
            let mut y = rect.min.y + (img_rect.center().y - rect.min.y) % step; while y < rect.max.y { painter.hline(rect.x_range(), y, g); y += step; }
        }
        if let (Tool::Canvas, Some(cv)) = (self.tool, self.canv) {
            let r = Rect::from_min_max(to_scr(cv.min), to_scr(cv.max));
            let fill = match self.d_pad_color { Some(c) => Color32::from_rgba_unmultiplied(c.0[0], c.0[1], c.0[2], c.0[3]), None => Color32::from_rgba_unmultiplied(200, 200, 200, 160) };
            for part in rect_minus(r, img_rect) { painter.rect_filled(part, 0.0, fill); }
            for part in rect_minus(img_rect, r) { painter.rect_filled(part, 0.0, Color32::from_black_alpha(150)); }
            painter.rect_stroke(r, 0.0, Stroke::new(2.0_f32, Color32::from_rgb(61, 139, 255)), StrokeKind::Outside);
            for (_, q) in rect_handles(cv) { painter.circle(to_scr(q), 6.0, Color32::WHITE, Stroke::new(2.0_f32, Color32::from_rgb(61, 139, 255))); }
            painter.text(r.left_top() + vec2(4.0, -18.0), Align2::LEFT_TOP, format!("{:.0} x {:.0}", cv.width(), cv.height()), FontId::proportional(13.0), if self.dark { Color32::WHITE } else { Color32::from_rgb(30, 34, 40) });
        }

        // ---- interaction
        let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
        let shift = ctx.input(|i| i.modifiers.shift);
        let middle = ctx.input(|i| i.pointer.middle_down());
        self.ctrl_down = ctx.input(|i| i.modifiers.command);
        if resp.drag_started() {
            // start where the button went down, not where the drag was noticed
            let origin = ctx.input(|i| i.pointer.press_origin());
            if let Some(p) = origin.or(pointer) {
                let dp = to_doc(p);
                if self.space_pan || self.tool == Tool::Pan || middle { self.drag = Some(Drag::Pan { last: p }); } else { self.on_press(dp, zoom); }
            }
        }
        if resp.dragged() {
            if let Some(p) = pointer {
                if let Some(Drag::Pan { last }) = &mut self.drag { let d = p - *last; *last = p; self.docs[ai].pan += d; }
                else { self.on_drag(to_doc(p), shift, zoom); }
            }
        }
        if resp.drag_stopped() { if let Some(p) = pointer { self.on_release(to_doc(p), zoom); } self.drag = None; }
        if resp.clicked() { if let Some(p) = pointer { self.on_click(to_doc(p), zoom); } }
        if resp.double_clicked() {
            if let Some(p) = pointer {
                if let Some(id) = self.hit(to_doc(p), zoom) { if matches!(self.obj(id).map(|o| &o.kind), Some(Kind::Text { .. })) { self.sel = Some(id); self.editing = Some(id); self.docs[ai].doc.checkpoint(); } }
            }
        }
        // a double click applies, like Enter
        if resp.double_clicked() {
            match self.tool {
                Tool::Crop => self.apply_crop(), Tool::Perspective => self.apply_perspective(), Tool::Rotate => self.apply_rotate(), Tool::Canvas => self.apply_canvas(),
                // not for Remove colours: there each click picks a colour, and two quick clicks applied the removal
                // at once and emptied the list of picked colours
                Tool::Area => { if let (Some(a), Some(pp)) = (self.area, pointer) { if a.contains(to_doc(pp)) { self.crop_area(); } } }
                _ => {}
            }
        }
        // right button: one click waits a moment in case a second one follows
        if resp.secondary_clicked() {
            let now = Instant::now();
            match self.rclick { Some((t, _)) if now.duration_since(t) < Duration::from_millis(350) => { self.rclick = None; self.right_double(); } _ => { self.rclick = pointer.map(|pp| (now, pp)); } }
        }
        if let Some((t, pp)) = self.rclick {
            if t.elapsed() >= Duration::from_millis(350) { self.rclick = None; self.right_single(pp); } else { ctx.request_repaint_after(Duration::from_millis(40)); }
        }

        // cursor
        if resp.hovered() {
            let icon = if self.space_pan || self.tool == Tool::Pan { egui::CursorIcon::Grab } else {
                match self.tool { Tool::Select => egui::CursorIcon::Default, Tool::Text => egui::CursorIcon::Text, _ => egui::CursorIcon::Crosshair }
            };
            ctx.set_cursor_icon(icon);
        }

        // ---- overlays: selection, crop, quad, colour region
        let blue = Color32::from_rgb(61, 139, 255);
        let handle = |p: Pos2| { painter.circle(p, 5.5, Color32::WHITE, Stroke::new(2.0_f32, blue)); };
        if let Some(id) = self.sel {
            if let Some(o) = self.obj(id).cloned() {
                let ts = render::text_size(&o);
                let bb = o.bbox(ts);
                let c = bb.center();
                if let Kind::Image { quad: Some(q), .. } = &o.kind {
                    painter.add(egui::Shape::closed_line(q.iter().map(|p| to_scr(*p)).collect(), Stroke::new(1.5_f32, blue)));
                } else if !matches!(o.kind, Kind::Arrow { .. }) {
                    let r = if o.can_rotate() { o.rot } else { 0.0 };
                    let corners: Vec<Pos2> = [bb.left_top(), bb.right_top(), bb.right_bottom(), bb.left_bottom()].iter().map(|q| to_scr(rotate_pt(*q, c, r))).collect();
                    painter.add(egui::Shape::closed_line(corners, Stroke::new(1.0_f32, blue)));
                }
                let hs = handles_of(&o, ts, zoom);
                if let Some((_, rp)) = hs.iter().find(|(h, _)| *h == Handle::Rot) {
                    let top = rotate_pt(pos2(c.x, bb.min.y), c, o.rot);
                    painter.line_segment([to_scr(top), to_scr(*rp)], Stroke::new(1.0_f32, blue));
                }
                for (h, p) in hs { if h == Handle::Rot { painter.circle(to_scr(p), 6.5, blue, Stroke::new(2.0_f32, Color32::WHITE)); } else { handle(to_scr(p)); } }
            }
        }
        if let Some(id) = self.editing {
            if let Some(o) = self.obj(id) {
                let bb = o.bbox(render::text_size(o));
                let r = Rect::from_min_max(to_scr(bb.min), to_scr(bb.max)).expand(3.0);
                painter.rect_stroke(r, 2.0, Stroke::new(1.5_f32, Color32::from_rgb(255, 204, 0)), StrokeKind::Outside);
                // blinking caret at the end of the text
                let on = (ctx.input(|i| i.time) * 2.0) as i64 % 2 == 0;
                if on { let x = if o.rtl_text() { r.min.x + 1.0 } else { r.max.x - 1.0 }; painter.line_segment([pos2(x, r.max.y - 4.0 - 20.0f32.min(r.height() - 6.0)), pos2(x, r.max.y - 4.0)], Stroke::new(2.0_f32, Color32::from_rgb(255, 204, 0))); }
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
        if let Some(a) = self.area {
            let r = Rect::from_min_max(to_scr(a.min), to_scr(a.max));
            let pts = vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            painter.add(egui::Shape::line(pts.clone(), Stroke::new(1.5_f32, Color32::WHITE)));
            let off = ((ctx.input(|i| i.time) * 12.0) % 12.0) as f32;
            painter.extend(egui::Shape::dashed_line_with_offset(&pts, Stroke::new(1.5_f32, Color32::from_rgb(20, 24, 30)), &[6.0], &[6.0], off));
            ctx.request_repaint_after(Duration::from_millis(90));
            for (_, p) in rect_handles(a) { handle(to_scr(p)); }
            painter.text(r.left_top() + vec2(4.0, -18.0), Align2::LEFT_TOP, format!("{:.0} x {:.0}", a.width(), a.height()), FontId::proportional(13.0), Color32::WHITE);
        }
        if let Some(c) = self.crop {
            let r = Rect::from_min_max(to_scr(c.min), to_scr(c.max));
            let dim = Color32::from_black_alpha(140);
            for part in [Rect::from_min_max(rect.min, pos2(rect.max.x, r.min.y)), Rect::from_min_max(pos2(rect.min.x, r.max.y), rect.max), Rect::from_min_max(pos2(rect.min.x, r.min.y), pos2(r.min.x, r.max.y)), Rect::from_min_max(pos2(r.max.x, r.min.y), pos2(rect.max.x, r.max.y))] {
                if part.is_positive() { painter.rect_filled(part, 0.0, dim); }
            }
            painter.rect_stroke(r, 0.0, Stroke::new(1.5_f32, Color32::WHITE), StrokeKind::Outside);
            for i in 1..3 { let f = i as f32 / 3.0; let s = Stroke::new(1.0_f32, Color32::from_white_alpha(90));
                painter.line_segment([pos2(r.min.x + r.width() * f, r.min.y), pos2(r.min.x + r.width() * f, r.max.y)], s);
                painter.line_segment([pos2(r.min.x, r.min.y + r.height() * f), pos2(r.max.x, r.min.y + r.height() * f)], s); }
            for (_, p) in rect_handles(c) { handle(to_scr(p)); }
            painter.text(r.left_top() + vec2(4.0, -18.0), Align2::LEFT_TOP, format!("{:.0} x {:.0}", c.width(), c.height()), FontId::proportional(13.0), Color32::WHITE);
        }
        if let Some(q) = self.quad {
            let pts: Vec<Pos2> = q.iter().map(|p| to_scr(*p)).collect();
            for i in 0..4 { painter.line_segment([pts[i], pts[(i + 1) % 4]], Stroke::new(2.5_f32, blue)); }
            for i in 1..3 { let f = i as f32 / 3.0; let s = Stroke::new(1.0_f32, Color32::from_white_alpha(110));
                painter.line_segment([pts[0].lerp(pts[1], f), pts[3].lerp(pts[2], f)], s); painter.line_segment([pts[0].lerp(pts[3], f), pts[1].lerp(pts[2], f)], s); }
            for p in &pts { painter.circle(*p, 9.0, Color32::from_rgba_unmultiplied(61, 139, 255, 90), Stroke::new(2.5_f32, Color32::WHITE)); }
            // magnifier while dragging a corner
            if let (Some(Drag::Handle { h: Handle::Quad(i), .. }), Some((Some(t), tr_))) = (&self.drag, self.tiles.iter().find(|(t, r)| t.is_some() && r.expand(1.0).contains(q[match &self.drag { Some(Drag::Handle { h: Handle::Quad(i), .. }) => *i as usize, _ => 0 }]))) {
                let c = q[*i as usize]; let sp = pts[*i as usize];
                let mag = Rect::from_center_size(sp + vec2(if sp.x > rect.center().x { -110.0 } else { 110.0 }, -90.0), Vec2::splat(140.0));
                let span = 140.0 / (zoom * 4.0);
                let _ = size;
                let uv = Rect::from_center_size(pos2((c.x - tr_.min.x) / tr_.width(), (c.y - tr_.min.y) / tr_.height()), vec2(span / tr_.width(), span / tr_.height()));
                painter.rect_filled(mag, 6.0, Color32::BLACK);
                painter.image(t.id(), mag, uv, Color32::WHITE);
                painter.line_segment([mag.center() - vec2(12.0, 0.0), mag.center() + vec2(12.0, 0.0)], Stroke::new(1.5_f32, blue));
                painter.line_segment([mag.center() - vec2(0.0, 12.0), mag.center() + vec2(0.0, 12.0)], Stroke::new(1.5_f32, blue));
                painter.rect_stroke(mag, 6.0, Stroke::new(2.0_f32, Color32::WHITE), StrokeKind::Outside);
            }
        }
        if self.tool == Tool::RemoveColors {
            if let Some(r) = self.crm.region {
                let sr = Rect::from_min_max(to_scr(r.min), to_scr(r.max));
                painter.rect_stroke(sr, 0.0, Stroke::new(2.0_f32, Color32::from_rgb(255, 204, 0)), StrokeKind::Outside);
            }
        }
        if let Some(Drag::Region { start }) = &self.drag {
            if let Some(p) = self.hover_doc.or(pointer.map(to_doc)) {
                let r = Rect::from_two_pos(to_scr(*start), to_scr(p));
                painter.rect_stroke(r, 0.0, Stroke::new(1.5_f32, Color32::from_rgb(255, 204, 0)), StrokeKind::Outside);
            }
        }
        if let Some(Drag::Stamp { start }) = &self.drag {
            if let Some(p) = pointer { painter.line_segment([to_scr(*start), p], Stroke::new(2.0_f32, rgba_c32(self.st.color))); }
        }
    }

    fn open_colors(&mut self) { if !self.docs.is_empty() { self.cm_preview = None; self.dialog = Dialog::Colors; } }
    fn update_cm_preview(&mut self) -> u64 {
        let Some(d) = self.docs.get(self.active) else { return 0 };
        let mut k: u64 = 1469598103934665603;
        let mut mix = |v: u64| { k ^= v; k = k.wrapping_mul(1099511628211); };
        mix(d.doc.rev); mix(self.cm_mode as u64 + 1); mix(self.cm_amount.to_bits() as u64); mix(self.active as u64);
        if self.cm_preview.as_ref().map(|(pk, _)| *pk) != Some(k) {
            let mode = ops::COLOR_MODES.get(self.cm_mode).map(|m| m.0).unwrap_or("gray");
            let img = ops::color_mode(&d.doc.base, mode, self.cm_amount);
            self.cm_preview = Some((k, Arc::new(img)));
        }
        k
    }
    fn update_crm_preview(&mut self) -> u64 {
        // a cheap key from the parameters
        let mut k: u64 = 1469598103934665603;
        let mut mix = |v: u64| { k ^= v; k = k.wrapping_mul(1099511628211); };
        mix(self.docs[self.active].doc.rev); mix(self.crm.tol.to_bits() as u64); mix(self.crm.soft.to_bits() as u64);
        for c in &self.crm.colors { mix(u32::from_le_bytes(c.0) as u64); }
        if let Some(r) = self.crm.region { for v in [r.min.x, r.min.y, r.max.x, r.max.y] { mix(v.to_bits() as u64); } }
        if k != self.crm.key || self.crm.preview.is_none() {
            let d = &self.docs[self.active].doc;
            let img = ops::remove_colors(&d.base, self.crm.region, &self.crm.colors, self.crm.tol, self.crm.soft);
            self.crm.preview = Some(Arc::new(img));
            self.crm.key = k;
        }
        k
    }

    fn hit(&self, p: Pos2, zoom: f32) -> Option<u64> {
        let d = self.docs.get(self.active)?;
        let tol = 6.0 / zoom;
        let p0 = p;
        for o in d.doc.objs.iter().rev() {
            let p = if o.can_rotate() && o.rot != 0.0 { rotate_pt(p0, o.bbox(render::text_size(o)).center(), -o.rot) } else { p0 };
            let hitme = match &o.kind {
                Kind::Arrow { a, b, ctrl, style } => {
                    if style.body == Body::Curved {
                        let mut prev = *a; let mut best = f32::MAX;
                        for i in 1..=24 { let t = i as f32 / 24.0; let q = pos2((1.0 - t).powi(2) * a.x + 2.0 * (1.0 - t) * t * ctrl.x + t * t * b.x, (1.0 - t).powi(2) * a.y + 2.0 * (1.0 - t) * t * ctrl.y + t * t * b.y); best = best.min(dist_to_segment(p, prev, q)); prev = q; }
                        best < o.width + tol
                    } else { dist_to_segment(p, *a, *b) < o.width + tol }
                }
                Kind::Pen { pts, .. } => pts.windows(2).any(|w| dist_to_segment(p, w[0], w[1]) < o.width / 2.0 + tol) || pts.len() == 1 && (pts[0] - p).length() < o.width + tol,
                Kind::Shape { fill: None, shape, .. } if !matches!(shape, ShapeKind::Check | ShapeKind::Cross) => {
                    let bb = o.bbox(None); bb.expand(tol).contains(p) && !bb.shrink(o.width + tol * 2.0).contains(p)
                }
                _ => o.bbox(render::text_size(o)).expand(tol).contains(p),
            };
            if hitme { return Some(o.id); }
        }
        None
    }

    fn on_press(&mut self, p: Pos2, zoom: f32) {
        let ai = self.active;
        let tol = 9.0 / zoom;
        if let Some(id) = self.editing { if !self.obj(id).map(|o| o.bbox(render::text_size(o)).expand(tol).contains(p)).unwrap_or(false) { self.finish_text(); } }
        // the handles of the selected item work with any drawing tool
        if !matches!(self.tool, Tool::Select | Tool::Crop | Tool::Perspective | Tool::RemoveColors | Tool::Rotate | Tool::Canvas) {
            if let Some(o) = self.sel.and_then(|id| self.obj(id)).cloned() {
                if let Some((h, _)) = handles_of(&o, render::text_size(&o), zoom).into_iter().find(|(_, hp)| (*hp - p).length() < tol) {
                    self.drag = Some(Drag::Handle { h, moved: false, orig: o }); return;
                }
            }
        }
        match self.tool {
            Tool::Select => {
                if let Some(id) = self.sel {
                    if let Some(o) = self.obj(id).cloned() {
                        if let Some((h, _)) = handles_of(&o, render::text_size(&o), zoom).into_iter().find(|(_, hp)| (*hp - p).length() < tol) {
                            self.drag = Some(Drag::Handle { h, moved: false, orig: o }); return;
                        }
                    }
                }
                self.sel = self.hit(p, zoom);
                self.load_style_from_sel();
                if self.sel.is_some() { self.drag = Some(Drag::Move { last: p, moved: false }); }
            }
            Tool::Rotate => {
                let c = (self.docs[ai].doc.size() / 2.0).to_pos2();
                self.drag = Some(Drag::RotDrag { a0: (p - c).angle().to_degrees(), base: self.rot_deg });
            }
            Tool::Canvas => {
                if let Some(cv) = self.canv {
                    if let Some((h, _)) = rect_handles(cv).into_iter().find(|(_, hp)| (*hp - p).length() < tol * 1.3) { self.drag = Some(Drag::CanvHandle { h }); return; }
                    if cv.contains(p) { self.drag = Some(Drag::CanvMove { last: p }); }
                }
            }
            Tool::Area => {
                if let Some(a) = self.area {
                    if let Some((h, _)) = rect_handles(a).into_iter().find(|(_, hp)| (*hp - p).length() < tol) { self.drag = Some(Drag::AreaHandle { h }); return; }
                    if a.contains(p) {
                        // lift the selected pixels into a piece that can be moved
                        self.lift_area(self.ctrl_down);
                        if self.sel.is_some() { self.drag = Some(Drag::Move { last: p, moved: false }); }
                        return;
                    }
                }
                self.area = None;
                self.drag = Some(Drag::AreaNew { start: p });
            }
            Tool::Crop => {
                if let Some(c) = self.crop {
                    if let Some((h, _)) = rect_handles(c).into_iter().find(|(_, hp)| (*hp - p).length() < tol) { self.drag = Some(Drag::CropHandle { h }); return; }
                    if c.contains(p) { self.drag = Some(Drag::CropMove { last: p }); return; }
                }
                self.drag = Some(Drag::CropNew { start: p });
            }
            Tool::Perspective => {
                if let Some(q) = self.quad { if let Some(i) = (0..4).find(|i| (q[*i] - p).length() < tol * 1.6) { self.drag = Some(Drag::Handle { h: Handle::Quad(i as u8), moved: false, orig: dummy_obj() }); } }
            }
            Tool::RemoveColors => { self.drag = Some(Drag::Region { start: p }); }
            Tool::Stamp => { self.drag = Some(Drag::Stamp { start: p }); }
            Tool::Text | Tool::Eyedrop | Tool::Pan => {}
            _ => {
                // start a new object
                let id = self.new_id();
                let st = &self.st;
                let kind = match self.tool {
                    Tool::Arrow => Kind::Arrow { a: p, b: p, ctrl: p, style: ARROW_PRESETS[st.arrow].1 },
                    Tool::Shape => Kind::Shape { rect: Rect::from_min_max(p, p), shape: st.shape, fill: st.fill },
                    Tool::Pen => Kind::Pen { pts: vec![p], highlighter: false },
                    Tool::Highlighter => Kind::Pen { pts: vec![p], highlighter: true },
                    Tool::Blur => Kind::Blur { rect: Rect::from_min_max(p, p), strength: st.blur, pixelate: false },
                    Tool::Pixelate => Kind::Blur { rect: Rect::from_min_max(p, p), strength: st.pixel, pixelate: true },
                    Tool::Spotlight => Kind::Spotlight { rect: Rect::from_min_max(p, p), ellipse: st.spot_ellipse, dim: st.spot_dim },
                    _ => return,
                };
                let (color, width) = match self.tool { Tool::Highlighter => (st.hl_color, st.hl_width), Tool::Pen => (st.color, st.pen_width), _ => (st.color, st.width) };
                let o = Obj { id, kind, color, width, dashed: st.dashed && matches!(self.tool, Tool::Arrow | Tool::Shape), shadow: st.shadow && !matches!(self.tool, Tool::Highlighter), opacity: if matches!(self.tool, Tool::Arrow | Tool::Shape | Tool::Pen) { st.opacity } else { 1.0 }, rot: 0.0 };
                let d = &mut self.docs[ai].doc;
                d.checkpoint(); d.objs.push(o); d.touch();
                self.sel = None;
                self.drag = Some(Drag::New { start: p, id });
            }
        }
    }
    fn on_drag(&mut self, p: Pos2, shift: bool, _zoom: f32) {
        let ai = self.active;
        let Some(drag) = self.drag.as_mut() else { return };
        match drag {
            Drag::New { start, id } => {
                let (start, id) = (*start, *id);
                let d = &mut self.docs[ai].doc;
                if let Some(o) = d.objs.iter_mut().find(|o| o.id == id) {
                    match &mut o.kind {
                        Kind::Arrow { a, b, ctrl, style } => {
                            let mut q = p;
                            if shift { let v = p - *a; let ang = (v.y.atan2(v.x) / (std::f32::consts::PI / 4.0)).round() * std::f32::consts::PI / 4.0; q = *a + vec2(ang.cos(), ang.sin()) * v.length(); }
                            *b = q; *ctrl = if style.body == Body::Curved { default_ctrl(*a, *b) } else { a.lerp(*b, 0.5) };
                        }
                        Kind::Shape { rect, .. } | Kind::Blur { rect, .. } | Kind::Spotlight { rect, .. } => {
                            let mut q = p;
                            if shift { let v = p - start; let m = v.x.abs().max(v.y.abs()); q = start + vec2(m * v.x.signum(), m * v.y.signum()); }
                            *rect = Rect::from_two_pos(start, q);
                        }
                        Kind::Pen { pts, highlighter } => {
                            if *highlighter && shift { *pts = vec![pts[0], pos2(p.x, pts[0].y)]; }
                            else if pts.last().map(|l| (*l - p).length() > 1.2).unwrap_or(true) { pts.push(p); }
                        }
                        _ => {}
                    }
                    d.touch();
                }
            }
            Drag::Move { last, moved } => {
                let delta = p - *last; *last = p;
                let first = !*moved; *moved = true;
                if let Some(id) = self.sel {
                    let d = &mut self.docs[ai].doc;
                    if first { d.checkpoint(); }
                    if let Some(o) = d.objs.iter_mut().find(|o| o.id == id) { o.translate(delta); }
                    d.touch();
                    self.live_shift += delta;
                }
            }
            Drag::Handle { h, moved, orig } => {
                let h = *h; let first = !*moved; *moved = true; let orig = orig.clone();
                if let Handle::Quad(i) = h { if let Some(q) = &mut self.quad { let s = self.docs[ai].doc.size(); q[i as usize] = pos2(p.x.clamp(0.0, s.x), p.y.clamp(0.0, s.y)); } return; }
                let Some(id) = self.sel else { return };
                let d = &mut self.docs[ai].doc;
                if first { d.checkpoint(); }
                if let Some(o) = d.objs.iter_mut().find(|o| o.id == id) {
                    apply_handle_rot(o, &orig, h, p, shift);
                    // pictures turn see-through while their corners move, to line them up with what is behind
                    if matches!(o.kind, Kind::Image { .. }) && h != Handle::Rot { o.opacity = (orig.opacity * 0.5).max(0.15); }
                }
                d.touch();
            }
            Drag::CropNew { start } => { let s = *start; self.crop = Some(Rect::from_two_pos(s, p)); }
            Drag::CropHandle { h } => { if let (Some(c), Handle::Corner(i)) = (self.crop, *h) { self.crop = Some(move_rect_handle(c, i, p)); } }
            Drag::CropMove { last } => { let d = p - *last; *last = p; if let Some(c) = &mut self.crop { *c = c.translate(d); } }
            Drag::RotDrag { a0, base } => {
                let c = (self.docs[ai].doc.size() / 2.0).to_pos2();
                let mut d = *base + ((p - c).angle().to_degrees() - *a0);
                while d > 180.0 { d -= 360.0; } while d <= -180.0 { d += 360.0; }
                self.rot_deg = if shift { (d / 15.0).round() * 15.0 } else { (d * 10.0).round() / 10.0 };
            }
            Drag::CanvHandle { h } => { if let (Some(c), Handle::Corner(i)) = (self.canv, *h) { let r = move_rect_handle(c, i, p.round()); if r.width() >= 1.0 && r.height() >= 1.0 { self.canv = Some(r); } } }
            Drag::CanvMove { last } => { let d = (p - *last).round(); if d != Vec2::ZERO { *last += d; if let Some(c) = &mut self.canv { *c = c.translate(d); } } }
            Drag::AreaNew { start } => { let s = *start; self.area = Some(Rect::from_two_pos(s, p)); }
            Drag::AreaHandle { h } => { if let (Some(a), Handle::Corner(i)) = (self.area, *h) { self.area = Some(move_rect_handle(a, i, p)); } }
            Drag::Region { .. } | Drag::Stamp { .. } | Drag::Pan { .. } => {}
        }
    }
    fn on_release(&mut self, p: Pos2, zoom: f32) {
        let ai = self.active;
        match self.drag.take() {
            Some(Drag::New { start, id }) => {
                let d = &mut self.docs[ai].doc;
                let small = (p - start).length() < 3.0 / zoom;
                let is_pen = d.objs.iter().any(|o| o.id == id && matches!(o.kind, Kind::Pen { .. }));
                if small && !is_pen { d.objs.retain(|o| o.id != id); d.discard_checkpoint(); d.touch(); }
                else { self.sel = if is_pen { None } else { Some(id) }; }
            }
            Some(Drag::Stamp { start }) => {
                let id = self.new_id(); let tail_id = self.new_id();
                let st = &self.st;
                let d = &mut self.docs[ai].doc;
                d.checkpoint();
                if (p - start).length() > 18.0 / zoom {
                    d.objs.push(Obj { id: tail_id, kind: Kind::Arrow { a: start, b: p, ctrl: start.lerp(p, 0.5), style: ARROW_PRESETS[0].1 }, color: st.color, width: (st.stamp_size * 0.07).max(2.0), dashed: false, shadow: st.shadow, opacity: 1.0, rot: 0.0 });
                }
                d.objs.push(Obj { id, kind: Kind::Stamp { c: start, num: d.next_num, fmt: st.fmt, shape: st.stamp_shape, style: st.stamp_style, size: st.stamp_size }, color: st.color, width: 2.0, dashed: false, shadow: st.shadow, opacity: 1.0, rot: 0.0 });
                d.next_num += 1; d.touch();
            }
            Some(Drag::Region { start }) => {
                if (p - start).length() > 4.0 / zoom { self.crm.region = Some(Rect::from_two_pos(start, p)); self.crm.key = 0; }
            }
            Some(Drag::AreaNew { .. }) | Some(Drag::AreaHandle { .. }) => {
                let sz = self.docs[ai].doc.size();
                self.area = self.area.map(|a| Rect::from_min_max(pos2(a.min.x.max(0.0).round(), a.min.y.max(0.0).round()), pos2(a.max.x.min(sz.x).round(), a.max.y.min(sz.y).round())));
                if self.area.map(|a| a.width() < 2.0 || a.height() < 2.0).unwrap_or(true) { self.area = None; }
            }
            Some(Drag::CropNew { .. }) | Some(Drag::CropHandle { .. }) => { if let Some(c) = self.crop { if c.width() < 3.0 || c.height() < 3.0 { self.crop = Some(Rect::from_min_size(Pos2::ZERO, self.docs[ai].doc.size())); } } }
            Some(Drag::Handle { orig, moved: true, .. }) if matches!(orig.kind, Kind::Image { .. }) => {
                // back to full strength after the see-through drag
                let d = &mut self.docs[ai].doc;
                if let Some(o) = d.objs.iter_mut().find(|o| o.id == orig.id) { o.opacity = orig.opacity; }
                d.touch();
            }
            _ => {}
        }
    }
    fn on_click(&mut self, p: Pos2, zoom: f32) {
        let ai = self.active;
        match self.tool {
            Tool::Text => {
                if let Some(id) = self.editing { if self.obj(id).map(|o| o.bbox(render::text_size(o)).contains(p)).unwrap_or(false) { return; } }
                self.finish_text();
                // clicking an existing text edits it
                if let Some(id) = self.hit(p, zoom) { if matches!(self.obj(id).map(|o| &o.kind), Some(Kind::Text { .. })) { self.sel = Some(id); self.editing = Some(id); self.docs[ai].doc.checkpoint(); self.load_style_from_sel(); return; } }
                let id = self.new_id();
                let st = &self.st;
                let style = TextStyle { size: st.text_size, font: st.font.clone(), bold: st.bold, bg: st.text_bg, outline: st.outline, outline_color: st.outline_color, outline_w: st.outline_w, frame: st.text_frame, frame_color: st.frame_color, frame_w: st.frame_w, fx: st.text_fx };
                let o = Obj { id, kind: Kind::Text { pos: pos2(p.x, p.y - st.text_size * 0.6), text: String::new(), style }, color: st.color, width: 1.0, dashed: false, shadow: st.shadow && st.text_bg.is_none(), opacity: st.opacity, rot: 0.0 };
                let d = &mut self.docs[ai].doc;
                d.checkpoint(); d.objs.push(o); d.touch();
                self.editing = Some(id); self.sel = Some(id);
            }
            Tool::Stamp => {
                if self.drag.is_none() {
                    let id = self.new_id(); let st = &self.st; let d = &mut self.docs[ai].doc;
                    d.checkpoint();
                    d.objs.push(Obj { id, kind: Kind::Stamp { c: p, num: d.next_num, fmt: st.fmt, shape: st.stamp_shape, style: st.stamp_style, size: st.stamp_size }, color: st.color, width: 2.0, dashed: false, shadow: st.shadow, opacity: 1.0, rot: 0.0 });
                    d.next_num += 1; d.touch();
                }
            }
            Tool::Eyedrop | Tool::RemoveColors => {
                if let Some(dr) = self.drawn.as_ref() {
                    let (x, y) = (p.x.floor() as i64, p.y.floor() as i64);
                    // pick from the original pixels when removing colours
                    let c = if self.tool == Tool::RemoveColors { let b = &self.docs[ai].doc.base; if x >= 0 && y >= 0 && (x as u32) < b.width() && (y as u32) < b.height() { let q = b.get_pixel(x as u32, y as u32); Some(Rgba([q[0], q[1], q[2], 255])) } else { None } }
                        else if x >= 0 && y >= 0 { dr.pixel(x as u32, y as u32).map(|q| Rgba([q[0], q[1], q[2], 255])) } else { None };
                    if let Some(c) = c {
                        if self.tool == Tool::Eyedrop {
                            self.st.color = c;
                            let hex = format!("#{:02X}{:02X}{:02X}", c.0[0], c.0[1], c.0[2]);
                            if let Some(cb) = self.clipboard.as_mut() { let _ = cb.set_text(hex.clone()); }
                            self.say(i18n::trf("Colour {} picked and copied", &[&hex]));
                            self.tool = Tool::Select;
                        } else {
                            if !self.crm.colors.contains(&c) {
                                if self.crm.colors.len() >= 16 { self.crm.colors.remove(0); }
                                self.crm.colors.push(c); self.crm.key = 0;
                            }
                        }
                    }
                }
            }
            Tool::Select => { self.sel = self.hit(p, zoom); self.load_style_from_sel(); }
            _ => {}
        }
    }

    // ------------------------------------------------------------------ dialogs
    fn stop_rec(&mut self) { if self.rec_hk.take().is_some() { platform::suspend_hotkeys(false); } }
    fn apply_border(&mut self) {
        let (t, c, r, sh) = (self.bd_w.round() as u32, self.bd_color, self.bd_radius, self.bd_shadow);
        if let Some(d) = self.cur() { let (img, off) = ops::frame(&d.doc.base, t, c, r, sh); d.doc.set_base_offset(img, off as f32, off as f32); d.fit_pending = true; }
    }
    fn apply_watermark(&mut self) {
        let Some(dv) = self.docs.get(self.active) else { return };
        let (dw, dh) = (dv.doc.w() as f32, dv.doc.h() as f32);
        let margin = dw.min(dh) * 0.03;
        let id = self.new_id();
        let mut o = if self.wm_kind == 1 {
            let Some(img) = self.wm_img.clone() else { return };
            let w = dw * self.wm_size * 3.0 / 100.0; let h = w * img.height() as f32 / img.width() as f32;
            Obj { id, kind: Kind::Image { img, rect: Rect::from_min_size(Pos2::ZERO, vec2(w, h)), quad: None }, color: Rgba::BLACK, width: 0.0, dashed: false, shadow: false, opacity: self.wm_opacity, rot: 0.0 }
        } else {
            if self.wm_text.trim().is_empty() { return; }
            let style = TextStyle::plain((dw.min(dh * 1.6) * self.wm_size / 100.0).max(10.0), text::default_font(), true, None, false);
            Obj { id, kind: Kind::Text { pos: Pos2::ZERO, text: self.wm_text.clone(), style }, color: self.wm_color, width: 1.0, dashed: false, shadow: false, opacity: self.wm_opacity, rot: 0.0 }
        };
        let bb = o.bbox(render::text_size(&o));
        if self.wm_pos == 5 {
            // repeated across the picture, fixed into it
            o.rot = self.wm_angle;
            let (sx, sy) = (bb.width() * 1.7 + margin * 2.0, bb.height() * 3.2 + margin);
            let mut list = Vec::new();
            let mut y = -sy * 0.5; let mut row = 0;
            while y < dh + sy {
                let mut x = if row % 2 == 0 { -sx * 0.25 } else { sx * 0.25 };
                while x < dw + sx { let mut c = o.clone(); c.translate(vec2(x, y) - bb.min.to_vec2()); list.push(c); x += sx; }
                y += sy; row += 1;
            }
            if let Some(d) = self.cur() {
                let mut pm = d.doc.base_pixmap();
                let mut s = false;
                for c in &list { render::draw_object(&mut pm, c, dw, dh, &mut s, &[]); }
                d.doc.checkpoint();
                d.doc.set_base(render::pixmap_to_image(&pm));
            }
            return;
        }
        let target = match self.wm_pos {
            0 => pos2(margin, margin), 1 => pos2(dw - margin - bb.width(), margin), 2 => pos2((dw - bb.width()) / 2.0, (dh - bb.height()) / 2.0),
            3 => pos2(margin, dh - margin - bb.height()), _ => pos2(dw - margin - bb.width(), dh - margin - bb.height()),
        };
        o.translate(target - bb.min);
        if self.wm_pos == 2 { o.rot = self.wm_angle; }
        if let Some(d) = self.cur() { d.doc.checkpoint(); d.doc.objs.push(o); d.doc.touch(); }
        self.sel = Some(id); self.tool = Tool::Select;
    }
    fn apply_caption(&mut self) {
        if self.cp_text.trim().is_empty() { return; }
        let Some(dv) = self.docs.get(self.active) else { return };
        let (dw, dh) = (dv.doc.w() as f32, dv.doc.h() as f32);
        let size = (dw * self.cp_size / 100.0).max(12.0);
        let id = self.new_id();
        let style = TextStyle::plain(size, self.st.font.clone(), false, None, false);
        let mut o = Obj { id, kind: Kind::Text { pos: Pos2::ZERO, text: self.cp_text.clone(), style }, color: self.cp_color, width: 1.0, dashed: false, shadow: false, opacity: 1.0, rot: 0.0 };
        let bb = o.bbox(render::text_size(&o));
        let pad = size * 0.7;
        let band = (bb.height() + pad * 2.0).round() as u32;
        let (below, align, bg) = (self.cp_below, self.cp_align, self.cp_bg);
        if let Some(d) = self.cur() {
            let (w, h) = (d.doc.w(), d.doc.h());
            d.doc.canvas(w, h + band, 0, if below { 0 } else { band as i64 }, Some(bg));
            let x = match align { 0 => pad, 2 => dw - pad - bb.width(), _ => (dw - bb.width()) / 2.0 };
            let y = if below { dh + pad } else { pad };
            o.translate(pos2(x, y) - bb.min);
            d.doc.objs.push(o); d.doc.touch(); d.fit_pending = true;
        }
    }
    fn dialogs(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let p = self.pal();
        let win = |t: &str| egui::Window::new(egui::RichText::new(t).font(ui::bold(15.5))).collapsible(false).resizable(false).pivot(Align2::CENTER_CENTER).default_pos(ui::spot(ctx, Align2::CENTER_CENTER, [0.0, 0.0])).constrain(true).min_width(380.0);
        let dlg = std::mem::replace(&mut self.dialog, Dialog::None);
        // Esc closes any dialog (but first cancels a shortcut being typed)
        if dlg != Dialog::None && self.rec_hk.is_none() && self.esc_pass != ctx.cumulative_pass_nr() && ctx.input(|i| i.key_pressed(Key::Escape)) { close = true; }
        // Enter presses the window's main button, unless a box or a button has the keyboard (then Enter is theirs)
        let enter = self.dialog_enter(ctx);
        match &dlg {
            Dialog::None => {}
            Dialog::Resize => {
                win(tr("Resize")).show(ctx, |ui| ui::column(ui, |ui| {
                    let (w0, h0) = self.docs.get(self.active).map(|d| (d.doc.w(), d.doc.h())).unwrap_or((1, 1));
                    ui::row(ui, |ui| { ui.label(tr("Width")); if ui.add(egui::DragValue::new(&mut self.d_w).range(1..=30000).suffix(" px")).changed() { if self.d_keep { self.d_h = (self.d_w as f32 * h0 as f32 / w0 as f32).round() as u32; } self.d_pct = self.d_w as f32 / w0 as f32 * 100.0; } });
                    ui::row(ui, |ui| { ui.label(tr("Height")); if ui.add(egui::DragValue::new(&mut self.d_h).range(1..=30000).suffix(" px")).changed() { if self.d_keep { self.d_w = (self.d_h as f32 * w0 as f32 / h0 as f32).round() as u32; } self.d_pct = self.d_h as f32 / h0 as f32 * 100.0; } });
                    ui::row(ui, |ui| { ui.label(tr("Percent")); if ui.add(egui::DragValue::new(&mut self.d_pct).range(1.0..=1000.0).suffix(" %")).changed() { self.d_w = (w0 as f32 * self.d_pct / 100.0).round().max(1.0) as u32; self.d_h = (h0 as f32 * self.d_pct / 100.0).round().max(1.0) as u32; } });
                    ui::check(ui, &mut self.d_keep, tr("Keep proportions"));
                    ui::row(ui, |ui| { for pc in [25.0, 50.0, 75.0, 150.0, 200.0] { if ui.button(format!("{}%", pc)).clicked() { self.d_pct = pc; self.d_w = (w0 as f32 * pc / 100.0).round() as u32; self.d_h = (h0 as f32 * pc / 100.0).round() as u32; } } });
                    ui::para(ui, "Arrows, text and numbers stay editable.", p.text2);
                    ui.add_space(8.0);
                    ui::row(ui, |ui| {
                        if ui::primary_key(ui, tr("Apply"), &p, enter, true) { let (w, h) = (self.d_w, self.d_h); if let Some(d) = self.cur() { d.doc.resize_to(w, h); d.fit_pending = true; } close = true; }
                        if ui::cancel_key(ui, tr("Cancel")).clicked() { close = true; }
                    });
                }));
            }
            Dialog::Canvas => {
                win(tr("Canvas size")).show(ctx, |ui| ui::column(ui, |ui| {
                    let (w0, h0) = self.docs.get(self.active).map(|d| (d.doc.w(), d.doc.h())).unwrap_or((1, 1));
                    ui::seg(ui, &mut self.cv_mode, &[(0u8, tr("Add space around")), (1u8, tr("Set exact size"))]);
                    ui.add_space(4.0);
                    self.unit_row(ui);
                    let (unit, dpi) = (self.cv_unit, self.cv_dpi);
                    let (nw, nh, x, y);
                    if self.cv_mode == 0 {
                        ui::check(ui, &mut self.d_pad_each, tr("Different size for each side"));
                        if self.d_pad_each {
                            // percent of the height for top and bottom, of the width for the sides
                            for (i, l) in ["Top", "Right", "Bottom", "Left"].iter().enumerate() { ui::row(ui, |ui| { ui.label(tr(l)); size_field(ui, &mut self.d_pad[i], unit, dpi, if i % 2 == 0 { h0 } else { w0 }, 0, 20000); }); }
                        } else {
                            let mut v = self.d_pad[0];
                            ui::row(ui, |ui| { ui.label(tr("All sides")); if size_field(ui, &mut v, unit, dpi, w0.min(h0), 0, 20000) { self.d_pad = [v; 4]; } });
                        }
                        let pd = self.d_pad;
                        nw = w0 + pd[1] + pd[3]; nh = h0 + pd[0] + pd[2]; x = pd[3] as i64; y = pd[0] as i64;
                    } else {
                        ui::row(ui, |ui| { ui.label(tr("Width")); size_field(ui, &mut self.cv_w, unit, dpi, w0, 1, 30000); });
                        ui::row(ui, |ui| { ui.label(tr("Height")); size_field(ui, &mut self.cv_h, unit, dpi, h0, 1, 30000); });
                        ui.label(tr("Position of the image"));
                        ui::grid_box(ui, |ui| { egui::Grid::new("anchor").spacing([3.0, 3.0]).show(ui, |ui| {
                            for i in 0..9u8 { let on = self.cv_anchor == i; let r = ui.add(egui::Button::new("").selected(on).min_size(vec2(30.0, 26.0))); let c = r.rect.center(); if on { ui.painter().circle_filled(c, 5.0, p.accent); } else { ui.painter().circle_stroke(c, 4.5, Stroke::new(1.5_f32, p.text2)); } if r.clicked() { self.cv_anchor = i; } if i % 3 == 2 { ui.end_row(); } }
                        }); });
                        nw = self.cv_w; nh = self.cv_h;
                        let (ax, ay) = ((self.cv_anchor % 3) as i64, (self.cv_anchor / 3) as i64);
                        x = (nw as i64 - w0 as i64) * ax / 2; y = (nh as i64 - h0 as i64) * ay / 2;
                    }
                    ui::row(ui, |ui| {
                        ui.label(tr("Background"));
                        if ui.add(egui::Button::new(tr("White")).selected(self.d_pad_color == Some(Rgba::WHITE))).clicked() { self.d_pad_color = Some(Rgba::WHITE); }
                        if ui.add(egui::Button::new(tr("Black")).selected(self.d_pad_color == Some(Rgba::BLACK))).clicked() { self.d_pad_color = Some(Rgba::BLACK); }
                        if ui.add(egui::Button::new(tr("Transparent")).selected(self.d_pad_color.is_none())).clicked() { self.d_pad_color = None; }
                        let mut c = rgba_c32(self.d_pad_color.unwrap_or(Rgba::WHITE)); if ui.color_edit_button_srgba(&mut c).changed() { self.d_pad_color = Some(c32_rgba(c)); }
                    });
                    ui.label(egui::RichText::new(i18n::trf("New size: {} x {} px", &[&nw, &nh])).color(p.text2));
                    ui.add_space(8.0);
                    ui::row(ui, |ui| {
                        if ui::primary_key(ui, tr("Apply"), &p, enter, true) { let c = self.d_pad_color; if let Some(d) = self.cur() { d.doc.canvas(nw.max(1), nh.max(1), x, y, c); d.fit_pending = true; } close = true; }
                        if ui::cancel_key(ui, tr("Cancel")).clicked() { close = true; }
                    });
                }));
            }
            Dialog::Pending => {
                // Esc skips this file
                let esc = close;
                self.pending_dialog(ctx, enter, &mut close);
                if esc { self.pending.pop_front(); self.pend_pick = 0; }
            }
            Dialog::Colors => {
                let w = egui::Window::new(egui::RichText::new(tr("Colours")).font(ui::bold(15.5))).collapsible(false).resizable(false).pivot(Align2::RIGHT_TOP).default_pos(ui::spot(ctx, Align2::RIGHT_TOP, [-20.0, 90.0])).constrain(true).min_width(340.0);
                w.show(ctx, |ui| ui::column(ui, |ui| {
                    ui::para(ui, "Changes the colours of the picture. Arrows, text and other items keep theirs.", p.text2);
                    ui.add_space(4.0);
                    let before = self.cm_mode;
                    ui::row_wrapped(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                        for (i, (_, name)) in ops::COLOR_MODES.iter().enumerate() {
                            if ui.add(egui::Button::new(tr(name)).selected(self.cm_mode == i).min_size(vec2(150.0, 28.0))).clicked() { self.cm_mode = i; }
                        }
                    });
                    let bw = ops::COLOR_MODES.get(self.cm_mode).map(|m| m.0 == "bw").unwrap_or(false);
                    if self.cm_mode != before { self.cm_amount = if bw { 50.0 } else { 100.0 }; }
                    ui.add_space(4.0);
                    ui::slider(ui, if bw { tr("Black below (%)") } else { tr("Strength (%)") }, &mut self.cm_amount, 0.0..=100.0);
                    ui::para(ui, "The image shows the result. Nothing changes until you press Apply.", p.text2);
                    ui.add_space(8.0);
                    ui::row(ui, |ui| {
                        if ui::primary_key(ui, tr("Apply"), &p, enter, true) {
                            let mode = ops::COLOR_MODES.get(self.cm_mode).map(|m| m.0).unwrap_or("gray");
                            let amt = self.cm_amount;
                            if let Some(d) = self.cur() { let out = ops::color_mode(&d.doc.base, mode, amt); d.doc.checkpoint(); d.doc.set_base(out); }
                            close = true;
                        }
                        if ui::cancel_key(ui, tr("Cancel")).clicked() { close = true; }
                    });
                }));
                if close { self.cm_preview = None; }
            }
            Dialog::Border => {
                win(tr("Border")).show(ctx, |ui| ui::column(ui, |ui| {
                    ui::slider(ui, tr("Thickness"), &mut self.bd_w, 0.0..=120.0);
                    ui::row(ui, |ui| {
                        ui.label(tr("Colour"));
                        for (c, n) in [(Rgba::WHITE, "White"), (Rgba::BLACK, "Black")] { if ui.add(egui::Button::new(tr(n)).selected(self.bd_color == c)).clicked() { self.bd_color = c; } }
                        let mut c = rgba_c32(self.bd_color); if ui.color_edit_button_srgba(&mut c).changed() { self.bd_color = c32_rgba(c); }
                    });
                    ui::slider(ui, tr("Rounded corners"), &mut self.bd_radius, 0.0..=120.0);
                    ui::check(ui, &mut self.bd_shadow, tr("Drop shadow"));
                    ui.add_space(8.0);
                    ui::row(ui, |ui| {
                        if ui::primary_key(ui, tr("Apply"), &p, enter, true) { self.apply_border(); close = true; }
                        if ui::cancel_key(ui, tr("Cancel")).clicked() { close = true; }
                    });
                }));
            }
            Dialog::Watermark => {
                win(tr("Watermark")).show(ctx, |ui| ui::column(ui, |ui| {
                    ui::seg(ui, &mut self.wm_kind, &[(0u8, tr("Text")), (1u8, tr("Logo image"))]);
                    ui.add_space(4.0);
                    if self.wm_kind == 0 {
                        ui.label(tr("Watermark text"));
                        text_field(ui, &mut self.wm_text, false);
                        ui::row(ui, |ui| {
                            ui.label(tr("Colour"));
                            for (c, n) in [(Rgba::WHITE, "White"), (Rgba::BLACK, "Black")] { if ui.add(egui::Button::new(tr(n)).selected(self.wm_color == c)).clicked() { self.wm_color = c; } }
                            let mut c = rgba_c32(self.wm_color); if ui.color_edit_button_srgba(&mut c).changed() { self.wm_color = c32_rgba(c); }
                        });
                    } else {
                        ui::row(ui, |ui| {
                            if ui.button(tr("Choose image")).clicked() { if let Some(f) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "bmp", "webp"]).pick_file() { if let Ok(i) = image::open(&f) { self.wm_img = Some(Arc::new(i.to_rgba8())); } } }
                            if let Some(i) = &self.wm_img { ui.label(format!("{} × {}", i.width(), i.height())); }
                        });
                    }
                    ui::slider(ui, tr("Size"), &mut self.wm_size, 1.0..=20.0);
                    let mut op = self.wm_opacity * 100.0;
                    if ui::slider(ui, tr("Opacity"), &mut op, 5.0..=100.0) { self.wm_opacity = op / 100.0; }
                    ui.label(tr("Position"));
                    let mut pos = self.wm_pos;
                    ui::seg(ui, &mut pos, &[(0u8, tr("Top left")), (1u8, tr("Top right")), (2u8, tr("Centre")), (3u8, tr("Bottom left")), (4u8, tr("Bottom right"))]);
                    if self.wm_kind == 0 { ui::seg(ui, &mut pos, &[(5u8, tr("Repeat across the image"))]); }
                    self.wm_pos = pos;
                    if self.wm_pos == 2 || self.wm_pos == 5 { ui::slider(ui, tr("Angle"), &mut self.wm_angle, -90.0..=90.0); }
                    ui::para(ui, "The watermark can be moved and edited like any text. The repeated one is fixed into the image.", p.text2);
                    ui.add_space(8.0);
                    ui::row(ui, |ui| {
                        let ok = if self.wm_kind == 0 { !self.wm_text.trim().is_empty() } else { self.wm_img.is_some() };
                        if ui::primary_key(ui, tr("Add"), &p, enter, ok) { self.apply_watermark(); close = true; }
                        if ui::cancel_key(ui, tr("Cancel")).clicked() { close = true; }
                    });
                }));
            }
            Dialog::Caption => {
                win(tr("Caption")).show(ctx, |ui| ui::column(ui, |ui| {
                    ui.label(tr("Caption text"));
                    text_field(ui, &mut self.cp_text, true);
                    ui::seg(ui, &mut self.cp_below, &[(true, tr("Below the image")), (false, tr("Above the image"))]);
                    ui::slider(ui, tr("Size"), &mut self.cp_size, 1.5..=10.0);
                    ui::row(ui, |ui| { ui.label(tr("Alignment")); ui::seg(ui, &mut self.cp_align, &[(0u8, tr("Left")), (1u8, tr("Centre")), (2u8, tr("Right"))]); });
                    ui::row(ui, |ui| { ui.label(tr("Text colour")); let mut c = rgba_c32(self.cp_color); if ui.color_edit_button_srgba(&mut c).changed() { self.cp_color = c32_rgba(c); } });
                    ui::row(ui, |ui| {
                        ui.label(tr("Background"));
                        for (c, n) in [(Rgba::WHITE, "White"), (Rgba::BLACK, "Black")] { if ui.add(egui::Button::new(tr(n)).selected(self.cp_bg == c)).clicked() { self.cp_bg = c; if c == Rgba::BLACK && self.cp_color.luma() < 128.0 { self.cp_color = Rgba::WHITE; } if c == Rgba::WHITE && self.cp_color.luma() > 200.0 { self.cp_color = Rgba([30, 30, 34, 255]); } } }
                        let mut c = rgba_c32(self.cp_bg); if ui.color_edit_button_srgba(&mut c).changed() { self.cp_bg = c32_rgba(c); }
                    });
                    ui.add_space(8.0);
                    ui::row(ui, |ui| {
                        if ui::primary_key(ui, tr("Add"), &p, enter, !self.cp_text.trim().is_empty()) { self.apply_caption(); close = true; }
                        if ui::cancel_key(ui, tr("Cancel")).clicked() { close = true; }
                    });
                }));
            }
            Dialog::Merge => {
                win(tr("Merge images")).show(ctx, |ui| ui::column(ui, |ui| {
                    if self.m_sel.len() != self.docs.len() { self.m_sel = vec![true; self.docs.len()]; }
                    ui.label(tr("Images to join (in tab order):"));
                    for (i, d) in self.docs.iter().enumerate() { let t = format!("{}  ({} × {})", i18n::vis(&d.doc.name), d.doc.w(), d.doc.h()); ui::check(ui, &mut self.m_sel[i], &t); }
                    if self.docs.len() < 2 { ui.label(egui::RichText::new(tr("Open or paste at least two images first.")).color(p.danger)); }
                    ui::seg(ui, &mut self.m_dir, &[(ops::MergeDir::Horizontal, tr("Side by side")), (ops::MergeDir::Vertical, tr("Stacked")), (ops::MergeDir::Grid, tr("Grid"))]);
                    if self.m_dir == ops::MergeDir::Grid { ui::slider(ui, tr("Columns"), &mut self.m_cols, 1..=6); }
                    ui::slider(ui, tr("Gap"), &mut self.m_gap, 0..=200);
                    ui::slider(ui, tr("Margin"), &mut self.m_pad, 0..=200);
                    ui::check(ui, &mut self.m_equal, tr("Same size"));
                    ui::row(ui, |ui| {
                        ui.label(tr("Background"));
                        if ui.add(egui::Button::new(tr("White")).selected(self.m_bg == Some(Rgba::WHITE))).clicked() { self.m_bg = Some(Rgba::WHITE); }
                        if ui.add(egui::Button::new(tr("Black")).selected(self.m_bg == Some(Rgba::BLACK))).clicked() { self.m_bg = Some(Rgba::BLACK); }
                        if ui.add(egui::Button::new(tr("Transparent")).selected(self.m_bg.is_none())).clicked() { self.m_bg = None; }
                    });
                    ui.add_space(8.0);
                    ui::row(ui, |ui| {
                        let n = self.m_sel.iter().filter(|b| **b).count();
                        if ui.add_enabled(n >= 2, egui::Button::new(egui::RichText::new(tr("Merge")).color(Color32::WHITE)).fill(p.accent).min_size(vec2(90.0, 30.0))).clicked() {
                            let flats: Vec<RgbaImage> = self.docs.iter_mut().enumerate().filter(|(i, _)| self.m_sel[*i]).map(|(_, d)| d.doc.flatten()).collect();
                            let refs: Vec<&RgbaImage> = flats.iter().collect();
                            if let Some(out) = ops::merge(&refs, self.m_dir, self.m_cols, self.m_gap, self.m_pad, self.m_bg, self.m_equal) { self.add_doc(out, "Merged", None); }
                            close = true;
                        }
                        if ui::cancel_key(ui, tr("Cancel")).clicked() { close = true; }
                    });
                }));
            }
            Dialog::SaveAll => {
                win(tr("Save all images")).show(ctx, |ui| ui::column(ui, |ui| {
                    ui.label(i18n::trf("{} open images", &[&self.docs.len()]));
                    ui::row(ui, |ui| { ui.label(tr("Format")); for f in ["png", "jpg", "pdf", "bmp", "webp"] { if ui.add(egui::Button::new(f.to_uppercase()).selected(self.sa_format == f)).clicked() { self.sa_format = f.to_string(); } } });
                    if self.sa_format == "pdf" { ui::check(ui, &mut self.sa_one_pdf, tr("Put all images in one PDF (one page each)")); }
                    ui.label(tr("Folder"));
                    ui::row(ui, |ui| {
                        if ui.button(tr("Browse")).clicked() { if let Some(pp) = rfd::FileDialog::new().set_directory(&self.sa_dir).pick_folder() { self.sa_dir = pp.to_string_lossy().to_string(); } }
                        ui.add(egui::TextEdit::singleline(&mut self.sa_dir).desired_width(280.0));
                    });
                    ui.add_space(8.0);
                    ui::row(ui, |ui| { if ui::primary_key(ui, tr("Save all"), &p, enter, true) { close = true; self.save_all(); } if ui::cancel_key(ui, tr("Cancel")).clicked() { close = true; } });
                }));
            }
            Dialog::AfterSave { path, count } => {
                let (path, count) = (path.clone(), *count);
                let is_pdf = path.extension().map(|e| e.eq_ignore_ascii_case("pdf")).unwrap_or(false);
                win(tr("Saved")).show(ctx, |ui| ui::column(ui, |ui| {
                    ui::row(ui, |ui| { ui.add(self.icon("i_check", 22.0)); ui.label(egui::RichText::new(if count > 1 && !is_pdf { i18n::trf("{} images saved", &[&count]) } else if count > 1 { i18n::trf("{} pages saved in one PDF", &[&count]) } else { tr("Image saved").to_string() }).font(ui::bold(15.0))); });
                    ui.label(egui::RichText::new(if count > 1 && !is_pdf { path.parent().map(|d| d.display().to_string()).unwrap_or_default() } else { path.display().to_string() }).size(12.5).color(p.text2));
                    ui.add_space(6.0);
                    ui.label(tr("What would you like to do now?"));
                    ui.add_space(4.0);
                    ui::row(ui, |ui| {
                        if ui.add(egui::Button::image_and_text(self.icon_white("i_folder", 16.0), egui::RichText::new(tr("Open folder")).color(Color32::WHITE)).fill(p.accent).min_size(vec2(0.0, 30.0))).clicked() {
                            if count > 1 && !is_pdf { if let Some(d) = path.parent() { platform::open_file(d); } } else { platform::reveal_file(&path); }
                            close = true;
                        }
                        if count == 1 || is_pdf { if ui.add(egui::Button::image_and_text(self.icon("i_image", 16.0), if is_pdf { tr("Open the file") } else { tr("Open the image") }).min_size(vec2(0.0, 30.0))).clicked() { platform::open_file(&path); close = true; } }
                        if ui::cancel_key(ui, tr("Close")).clicked() { close = true; }
                    });
                    ui.add_space(4.0);
                    let mut dont = !self.shared.settings.lock().unwrap().ask_after_save;
                    if ui::check(ui, &mut dont, tr("Don't ask again")) { let mut s = self.shared.settings.lock().unwrap(); s.ask_after_save = !dont; s.save(); self.s_edit.ask_after_save = !dont; }
                }));
                if ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter)) { close = true; }
            }
            Dialog::Settings => { self.settings_dialog(ctx, &mut close); }
            Dialog::Update => { self.update_dialog(ctx, &mut close); }
            Dialog::Print => { self.print_dialog(ctx, &mut close); }
            Dialog::Help => { self.help_dialog(ctx, &mut close); }
            Dialog::CloseTab(i) => {
                let i = *i;
                win(tr("Close image")).show(ctx, |ui| ui::column(ui, |ui| {
                    ui.label(tr("This image has changes that are not saved."));
                    ui.add_space(8.0);
                    ui::row(ui, |ui| {
                        if ui::primary_key(ui, tr("Save"), &p, enter, true) { self.active = i; self.save(false); self.close_tab(i); close = true; }
                        if ui::button(ui, tr("Close without saving")).clicked() { self.close_tab(i); close = true; }
                        if ui::cancel_key(ui, tr("Cancel")).clicked() { close = true; }
                    });
                }));
            }
            Dialog::Quit => {
                win(tr("Quit Lamha")).show(ctx, |ui| ui::column(ui, |ui| {
                    ui.label(tr("Some images have changes that are not saved."));
                    ui.add_space(8.0);
                    ui::row(ui, |ui| {
                        if ui::primary_key(ui, tr("Save all and quit"), &p, false, true) { self.open_save_all(); self.dialog = Dialog::None; let ask = self.shared.settings.lock().unwrap().ask_after_save; self.shared.settings.lock().unwrap().ask_after_save = false; self.save_all(); self.shared.settings.lock().unwrap().ask_after_save = ask; self.shared.quit.store(true, std::sync::atomic::Ordering::SeqCst); close = true; }
                        if ui::button(ui, tr("Quit without saving")).clicked() { self.shared.quit.store(true, std::sync::atomic::Ordering::SeqCst); close = true; }
                        if ui::cancel_key(ui, tr("Cancel")).clicked() { close = true; }
                    });
                }));
            }
        }
        // put the dialog back unless it was closed or replaced by another one
        let was_settings = matches!(dlg, Dialog::Settings);
        if !close && self.dialog == Dialog::None { self.dialog = dlg; }
        if close && was_settings { self.stop_rec(); }
    }
    fn dialog_enter(&self, ctx: &egui::Context) -> bool {
        self.rec_hk.is_none() && ctx.input(|i| i.key_pressed(Key::Enter) && i.modifiers.is_none()) && ctx.memory(|m| m.focused().is_none())
    }
    fn settings_dialog(&mut self, ctx: &egui::Context, close: &mut bool) {
        let enter = self.dialog_enter(ctx);
        let p = self.pal();
        let mut want_update = false;
        let status = self.shared.hk_status.lock().unwrap().clone();
        let saved = self.shared.settings.lock().unwrap().clone();
        let win = egui::Window::new(egui::RichText::new(tr("Settings")).font(ui::bold(15.5))).collapsible(false).resizable(false).pivot(Align2::CENTER_CENTER).default_pos(ui::spot(ctx, Align2::CENTER_CENTER, [0.0, 0.0])).constrain(true).min_width(520.0).max_height(ctx.content_rect().height() - 80.0);
        win.show(ctx, |ui| {
            // the settings, grouped by subject
            ui::seg(ui, &mut self.set_tab, &[(0u8, tr("General")), (1u8, tr("Capture")), (2u8, tr("Shortcuts")), (3u8, tr("Saving")), (4u8, tr("Tool bar and mouse")), (5u8, tr("About"))]);
            ui.separator();
            let tab = self.set_tab;
            egui::ScrollArea::vertical().max_height(ctx.content_rect().height() - 210.0).show(ui, |ui| ui::column(ui, |ui| {
                ui.set_width(500.0);
                if tab == 0 {
                ui::section(ui, tr("General"), &p);
                ui::row(ui, |ui| { ui.add(self.icon("i_language", 18.0)); ui.label(tr("Language")); let mut l = self.s_edit.lang.clone(); for (c, n) in [("en", "English".to_string()), ("ar", i18n::vis("العربية"))] { if ui.add(egui::Button::new(n).selected(l == c)).clicked() { l = c.into(); } } self.s_edit.lang = l; });
                ui::row(ui, |ui| { ui.add(self.icon(if self.dark { "i_moon" } else { "i_sun" }, 18.0)); ui.label(tr("Theme")); let mut t = self.s_edit.theme.clone(); for (c, n) in [("system", tr("Same as Windows")), ("light", tr("Light mode")), ("dark", tr("Dark"))] { if ui.add(egui::Button::new(n).selected(t == c)).clicked() { t = c.into(); } } self.s_edit.theme = t; });

                ui::section(ui, tr("Window"), &p);
                ui::check(ui, &mut self.s_edit.close_to_tray, tr("Keep running next to the clock when the window is closed"));
                ui::check(ui, &mut self.s_edit.start_with_windows, tr("Start with Windows"));
                ui::para(ui, "When it starts with Windows, Lamha waits next to the clock without opening its window. It opens at the size and place it had when you last closed it.", p.text2);

                ui::section(ui, tr("Updates"), &p);
                ui::check(ui, &mut self.s_edit.check_updates, tr("Check for a new version when Lamha starts"));
                ui::row(ui, |ui| {
                    let st = crate::update::state(&self.shared);
                    let busy = matches!(st, crate::update::UpState::Checking { .. } | crate::update::UpState::Downloading { .. });
                    if ui.add_enabled(!busy, egui::Button::new(tr("Check now"))).clicked() { crate::update::check(&self.shared, true); }
                    let t = match st {
                        crate::update::UpState::Checking { .. } => tr("Checking…").to_string(),
                        crate::update::UpState::UpToDate => i18n::trf("You have the latest version ({})", &[&crate::update::VERSION_LABEL]),
                        crate::update::UpState::Available(r) => i18n::trf("Version {} is available", &[&r.version]),
                        crate::update::UpState::Failed(e) => format!("{} {}", tr("Could not check:"), e),
                        _ => i18n::trf("This is version {}", &[&crate::update::VERSION_LABEL]),
                    };
                    ui.label(egui::RichText::new(t).color(p.text2));
                });
                if matches!(crate::update::state(&self.shared), crate::update::UpState::Available(_)) && ui::button(ui, tr("Update now")).clicked() { want_update = true; }
                }
                if tab == 2 {
                ui::section(ui, tr("Shortcuts"), &p);
                ui::para(ui, "Click Change, then press the keys you want, for example Ctrl+Shift+1. Esc cancels.", p.text2);
                let rows: [(&'static str, &'static str); 6] = [("Capture region", "region"), ("Full screen", "full"), ("Window", "window"), ("Scrolling capture", "scroll"), ("Repeat last region", "repeat"), ("Open image from clipboard", "paste")];
                let mut start = None; let mut clear = None;
                ui::grid_box(ui, |ui| { egui::Grid::new("hk").num_columns(4).spacing([10.0, 8.0]).show(ui, |ui| {
                    for (i, (label, key)) in rows.iter().enumerate() {
                        let val = hk_field(&mut self.s_edit, i).clone();
                        let saved_val = hk_field_ro(&saved, i);
                        let cells = |ui: &mut egui::Ui, which: u8, this: &mut Self, start: &mut Option<usize>, clear: &mut Option<usize>| match which {
                            0 => { ui.label(tr(label)); }
                            1 => {
                                let txt = if this.rec_hk == Some(i) { egui::RichText::new(tr("Press the keys…")).color(p.accent) } else if val.is_empty() { egui::RichText::new(tr("Off")).color(p.text2) } else { egui::RichText::new(val.clone()).font(ui::bold(14.0)) };
                                egui::Frame::new().fill(p.panel2).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 4)).show(ui, |ui| { ui.set_min_width(130.0); ui.label(txt); });
                            }
                            2 => { ui::row(ui, |ui| { if ui.button(tr("Change")).clicked() { *start = Some(i); } if !val.is_empty() && ui.button(tr("Turn off")).clicked() { *clear = Some(i); } }); }
                            _ => {
                                let st = status.iter().find(|(n, _)| n == key).map(|(_, ok)| *ok);
                                if val.is_empty() || val != saved_val { ui.label(""); }
                                else if st == Some(true) { ui::row(ui, |ui| { ui.add(self_icon(&this.icons, "i_check", this.dark, 15.0)); ui.label(egui::RichText::new(tr("Works")).color(Color32::from_rgb(40, 160, 80))); }); }
                                else if st == Some(false) { ui::row(ui, |ui| { ui.add(self_icon(&this.icons, "i_warn", this.dark, 15.0)); ui.label(egui::RichText::new(tr("Taken by another program")).color(p.danger)); }); }
                                else { ui.label(""); }
                            }
                        };
                        let order: [u8; 4] = if i18n::rtl() { [3, 2, 1, 0] } else { [0, 1, 2, 3] };
                        for w in order { cells(ui, w, self, &mut start, &mut clear); }
                        ui.end_row();
                    }
                }); });
                if let Some(i) = clear { hk_field(&mut self.s_edit, i).clear(); }
                if let Some(i) = start { if self.rec_hk.is_none() { platform::suspend_hotkeys(true); } self.rec_hk = Some(i); }
                // the same keys twice
                let vals: Vec<String> = (0..6).map(|i| hk_field_ro(&self.s_edit, i)).filter(|v| !v.is_empty()).collect();
                if (1..vals.len()).any(|i| vals[..i].contains(&vals[i])) { ui.label(egui::RichText::new(tr("This shortcut is already used above.")).color(p.danger)); }
                ui::row(ui, |ui| {
                    ui.label(tr("Print Screen key"));
                    egui::ComboBox::from_id_salt("prtsc").selected_text(tr(prtsc_label(&self.s_edit.prtsc))).show_ui(ui, |ui| {
                        for k in ["region", "full", "window", "scroll", "none"] { if ui.selectable_label(self.s_edit.prtsc == k, tr(prtsc_label(k))).clicked() { self.s_edit.prtsc = k.into(); } }
                    });
                    if let Some((_, ok)) = status.iter().find(|(n, _)| n == "prtsc") { if !ok && self.s_edit.prtsc == saved.prtsc { ui.add(self.icon("i_warn", 15.0)); ui.label(egui::RichText::new(tr("Taken by another program")).color(p.danger)); } }
                });
                ui::para(ui, "On Windows 11, turn off \"Use the Print screen key to open screen capture\" in Settings > Accessibility > Keyboard.", p.text2);

                }
                if tab == 1 {
                ui::section(ui, tr("After a capture"), &p);
                ui::check(ui, &mut self.s_edit.cap_bar, tr("Show the buttons (Edit, Save, Copy, Scrolling) after choosing the area"));
                ui.label(if self.s_edit.cap_bar { tr("Enter, a double click, a window or the full screen do this:") } else { tr("Straight after the capture:") });
                ui::check(ui, &mut self.s_edit.after_edit, tr("Open in editor"));
                ui::check(ui, &mut self.s_edit.after_save, tr("Save to folder"));
                ui::check(ui, &mut self.s_edit.after_copy, tr("Copy to the clipboard"));
                if !self.s_edit.after_edit && !self.s_edit.after_save && !self.s_edit.after_copy { ui::para(ui, "With nothing ticked, the capture opens in the editor.", p.text2); }
                ui::check(ui, &mut self.s_edit.auto_save, tr("Save every capture automatically to the folder"));
                ui::para(ui, "When this is on, each screenshot is saved as soon as it is taken, whatever happens next. Edits you save later go into the same file.", p.text2);

                }
                if tab == 3 {
                ui::section(ui, tr("Saving"), &p);
                ui.label(tr("Folder"));
                ui::row(ui, |ui| {
                    if ui.button(tr("Browse")).clicked() { if let Some(pp) = rfd::FileDialog::new().pick_folder() { self.s_edit.save_dir = pp.to_string_lossy().to_string(); } }
                    ui.add(egui::TextEdit::singleline(&mut self.s_edit.save_dir).desired_width(330.0));
                });
                ui::row(ui, |ui| {
                    ui.label(tr("File names start with"));
                    ui.add(egui::TextEdit::singleline(&mut self.s_edit.name_prefix).desired_width(140.0).hint_text("SSLamha"));
                    ui.label(egui::RichText::new(crate::config::capture_name(&self.s_edit.name_prefix)).color(p.text2));
                });
                ui::row(ui, |ui| { ui.label(tr("Format")); for f in ["png", "jpg", "pdf", "bmp", "webp"] { if ui.add(egui::Button::new(f.to_uppercase()).selected(self.s_edit.format == f)).clicked() { self.s_edit.format = f.to_string(); } } });
                ui::slider(ui, tr("JPG quality"), &mut self.s_edit.jpg_quality, 40..=100);
                // smaller files
                ui::section(ui, tr("File size"), &p);
                let mut pdf_jpeg = self.s_edit.pdf_quality > 0;
                if ui::check(ui, &mut pdf_jpeg, tr("Smaller PDF files (pictures stored as JPEG)")) { self.s_edit.pdf_quality = if pdf_jpeg { 80 } else { 0 }; }
                if self.s_edit.pdf_quality > 0 { ui::slider(ui, tr("PDF picture quality"), &mut self.s_edit.pdf_quality, 30..=100); }
                ui.label(tr("Shrink large pictures when saving (longest side)"));
                ui::seg(ui, &mut self.s_edit.max_side, &[(0u32, tr("Keep size")), (3840, "3840"), (2560, "2560"), (1920, "1920"), (1280, "1280")]);
                ui::check(ui, &mut self.s_edit.png_small, tr("Pack PNG files tighter (same quality, a little slower)"));
                ui::check(ui, &mut self.s_edit.ask_after_save, tr("Ask what to do after saving"));

                }
                if tab == 1 {
                ui::section(ui, tr("Scrolling capture"), &p);
                ui::seg(ui, &mut self.s_edit.scroll_manual, &[(false, tr("Scroll automatically")), (true, tr("I scroll it myself"))]);
                if self.s_edit.scroll_manual { ui::para(ui, "After you pick the area, scroll the window slowly with the mouse. The app joins the pictures as you go. Press Esc when you reach the end.", p.text2); }
                else { ui::para(ui, "If a window does not move by itself, the app switches to letting you scroll it.", p.text2); }
                ui::slider(ui, tr("Wheel steps per scroll"), &mut self.s_edit.scroll_notches, 1..=15);
                ui::slider(ui, tr("Wait after each scroll (ms)"), &mut self.s_edit.scroll_delay_ms, 150..=2000);
                ui::slider(ui, tr("Maximum screens"), &mut self.s_edit.scroll_max_frames, 5..=300);

                }
                if tab == 4 {
                ui::section(ui, tr("Tool bar"), &p);
                ui::seg(ui, &mut self.s_edit.tb_layout, &[(0u8, tr("One column")), (1u8, tr("Two columns")), (2u8, tr("Bar at the top")), (3u8, tr("Top and side"))]);
                ui::slider(ui, tr("Icon size"), &mut self.s_edit.tb_icon, 14..=40);
                ui::para(ui, "Tick the tools to show. Tools that do not fit go under the three dots button. Right-click a tool to hide it.", p.text2);
                for (t, name, _) in TOOLS {
                    let n = format!("{:?}", t);
                    ui::row(ui, |ui| {
                        let mut on = !self.s_edit.tb_hidden.contains(&n);
                        if ui::check(ui, &mut on, tr(name)) { if on { self.s_edit.tb_hidden.retain(|x| *x != n); } else { self.s_edit.tb_hidden.push(n.clone()); } }
                        if self.s_edit.tb_layout == 3 && on {
                            let mut top = self.s_edit.tb_top.contains(&n);
                            if ui::seg(ui, &mut top, &[(true, tr("Top")), (false, tr("Side"))]) { if top { self.s_edit.tb_top.push(n.clone()); } else { self.s_edit.tb_top.retain(|x| *x != n); } }
                        }
                    });
                }
                if ui::button(ui, tr("Show all tools")).clicked() { self.s_edit.tb_hidden.clear(); }

                ui::section(ui, tr("Right mouse button"), &p);
                ui.label(tr("One click on the picture"));
                ui::seg(ui, &mut self.s_edit.rb_click, &[(0u8, tr("Menu of all tools")), (1u8, tr("Back to Select")), (2u8, tr("Nothing"))]);
                ui::row(ui, |ui| {
                    ui.label(tr("Double click switches to"));
                    let cur = TOOLS.iter().find(|(t, _, _)| format!("{:?}", t) == self.s_edit.rb_double).map(|(_, n, _)| tr(n)).unwrap_or(tr("Nothing"));
                    egui::ComboBox::from_id_salt("rbdbl").selected_text(cur).height(420.0).show_ui(ui, |ui| {
                        if ui.selectable_label(self.s_edit.rb_double.is_empty(), tr("Nothing")).clicked() { self.s_edit.rb_double.clear(); }
                        for (t, n, _) in TOOLS { let k = format!("{:?}", t); if ui.selectable_label(self.s_edit.rb_double == k, tr(n)).clicked() { self.s_edit.rb_double = k; } }
                    });
                });
                ui::para(ui, "A double click with the left button applies crop, rotate, canvas size and corner crop, like Enter.", p.text2);
                }
                if tab == 5 {
                ui::section(ui, tr("About Lamha"), &p);
                self.about(ui);
                }
            }));
            ui.separator();
            ui::row(ui, |ui| {
                if ui::primary_key(ui, tr("Save"), &p, enter, true) {
                    self.stop_rec();
                    let mut new = self.s_edit.clone();
                    new.use_print_screen = new.prtsc != "none";
                    let old = self.shared.settings.lock().unwrap().clone();
                    *self.shared.settings.lock().unwrap() = new.clone();
                    new.save();
                    if new.start_with_windows != old.start_with_windows { platform::set_autostart(new.start_with_windows); }
                    if new.lang != old.lang { i18n::set_lang(&new.lang); }
                    if new.theme != old.theme { ui::apply_theme(ctx, &new.theme); }
                    platform::update_hotkeys();
                    *close = true;
                }
                if ui::cancel_key(ui, tr("Cancel")).clicked() { *close = true; }
                ui.label(egui::RichText::new(format!("Lamha {}", crate::update::VERSION_LABEL)).size(12.0).color(p.text2));
            });
        });
        if want_update { *close = true; self.shared.update_prompt.store(true, std::sync::atomic::Ordering::SeqCst); }
    }
}
fn self_icon(icons: &HashMap<String, TextureHandle>, k: &str, dark: bool, s: f32) -> egui::Image<'static> {
    let t = &icons[&format!("{}{}", k, if dark { "_d" } else { "_l" })];
    egui::Image::from_texture(egui::load::SizedTexture::new(t.id(), vec2(s, s)))
}
fn prtsc_label(k: &str) -> &'static str { match k { "full" => "Full screen", "window" => "Window", "scroll" => "Scrolling capture", "none" => "Nothing", _ => "Capture region" } }
fn hk_field(s: &mut Settings, i: usize) -> &mut String { match i { 0 => &mut s.hk_region, 1 => &mut s.hk_full, 2 => &mut s.hk_window, 3 => &mut s.hk_scroll, 4 => &mut s.hk_repeat, _ => &mut s.hk_paste } }
fn hk_field_ro(s: &Settings, i: usize) -> String { match i { 0 => s.hk_region.clone(), 1 => s.hk_full.clone(), 2 => s.hk_window.clone(), 3 => s.hk_scroll.clone(), 4 => s.hk_repeat.clone(), _ => s.hk_paste.clone() } }
/// key name as the shortcut parser understands it
fn key_name(k: Key) -> Option<String> {
    let n = format!("{:?}", k);
    if n.len() == 1 && n.chars().all(|c| c.is_ascii_uppercase()) { return Some(n); }
    if let Some(d) = n.strip_prefix("Num") { if d.len() == 1 { return Some(d.into()); } }
    if n.starts_with('F') && n[1..].parse::<u32>().is_ok() { return Some(n); }
    match k { Key::Insert => Some("Insert".into()), Key::Delete => Some("Delete".into()), Key::Home => Some("Home".into()), Key::End => Some("End".into()), Key::PageUp => Some("PageUp".into()), Key::PageDown => Some("PageDown".into()), Key::Space => Some("Space".into()), Key::Tab => Some("Tab".into()), _ => None }
}
fn text_field(ui: &mut egui::Ui, t: &mut String, multi: bool) -> egui::Response {
    // Arabic typed here is shown joined and in reading order
    let mut lay = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
        let s = i18n::vis(buf.as_str());
        let job = egui::text::LayoutJob::simple(s, egui::TextStyle::Body.resolve(ui.style()), ui.visuals().text_color(), wrap);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let te = if multi { egui::TextEdit::multiline(t).desired_rows(3) } else { egui::TextEdit::singleline(t) };
    ui.add(te.desired_width(f32::INFINITY).layouter(&mut lay))
}

// ------------------------------------------------------------------ handle helpers
fn dummy_obj() -> Obj { Obj { id: 0, kind: Kind::Pen { pts: vec![], highlighter: false }, color: Rgba::BLACK, width: 0.0, dashed: false, shadow: false, opacity: 1.0, rot: 0.0 } }
fn default_ctrl(a: Pos2, b: Pos2) -> Pos2 {
    let m = a.lerp(b, 0.5); let d = b - a; let n = vec2(-d.y, d.x) * 0.3;
    ctrl_from_mid(a, m + n, b)
}
fn rect_minus(a: Rect, b: Rect) -> Vec<Rect> {
    let mut v = Vec::new();
    let top = Rect::from_min_max(a.min, pos2(a.max.x, b.min.y.min(a.max.y)));
    let bot = Rect::from_min_max(pos2(a.min.x, b.max.y.max(a.min.y)), a.max);
    let (y0, y1) = (a.min.y.max(b.min.y), a.max.y.min(b.max.y));
    let left = Rect::from_min_max(pos2(a.min.x, y0), pos2(b.min.x.min(a.max.x), y1));
    let right = Rect::from_min_max(pos2(b.max.x.max(a.min.x), y0), pos2(a.max.x, y1));
    for r in [top, bot, left, right] { if r.width() > 0.0 && r.height() > 0.0 { v.push(r); } }
    v
}
fn rect_handles(r: Rect) -> Vec<(Handle, Pos2)> {
    let (a, b) = (r.min, r.max); let c = r.center();
    vec![(Handle::Corner(0), a), (Handle::Corner(1), pos2(c.x, a.y)), (Handle::Corner(2), pos2(b.x, a.y)), (Handle::Corner(3), pos2(b.x, c.y)),
         (Handle::Corner(4), b), (Handle::Corner(5), pos2(c.x, b.y)), (Handle::Corner(6), pos2(a.x, b.y)), (Handle::Corner(7), pos2(a.x, c.y))]
}
fn move_rect_handle(r: Rect, i: u8, p: Pos2) -> Rect {
    let (mut a, mut b) = (r.min, r.max);
    match i { 0 => a = p, 1 => a.y = p.y, 2 => { b.x = p.x; a.y = p.y } 3 => b.x = p.x, 4 => b = p, 5 => b.y = p.y, 6 => { a.x = p.x; b.y = p.y } _ => a.x = p.x }
    Rect::from_two_pos(a, b)
}
fn handles_of(o: &Obj, ts: Option<Vec2>, zoom: f32) -> Vec<(Handle, Pos2)> {
    let mut v = match &o.kind {
        Kind::Arrow { a, b, ctrl, style } => {
            let mut v = vec![(Handle::A, *a), (Handle::B, *b)];
            if style.body == Body::Curved { v.push((Handle::Ctrl, curve_mid(*a, *ctrl, *b))); }
            return v;
        }
        Kind::Image { quad: Some(q), .. } => return (0..4).map(|i| (Handle::ImgCorner(i as u8), q[i])).collect(),
        Kind::Shape { rect, .. } | Kind::Blur { rect, .. } | Kind::Spotlight { rect, .. } | Kind::Image { rect, .. } => rect_handles(Rect::from_two_pos(rect.min, rect.max)),
        Kind::Stamp { .. } | Kind::Text { .. } => { let bb = o.bbox(ts); vec![(Handle::Size, bb.max)] }
        Kind::Pen { .. } => return vec![],
    };
    if o.can_rotate() {
        let bb = o.bbox(ts);
        let c = bb.center();
        v.push((Handle::Rot, pos2(c.x, bb.min.y - 26.0 / zoom)));
        for (_, p) in v.iter_mut() { *p = rotate_pt(*p, c, o.rot); }
    }
    v
}
fn norm_deg(mut d: f32) -> f32 { while d > 180.0 { d -= 360.0; } while d <= -180.0 { d += 360.0; } d }
/// Handle drag that also works on turned objects: the opposite corner stays where it is
fn apply_handle_rot(o: &mut Obj, orig: &Obj, h: Handle, p: Pos2, shift: bool) {
    let bb0 = orig.bbox(render::text_size(orig)); let c0 = bb0.center();
    if h == Handle::Rot {
        let mut deg = (p.y - c0.y).atan2(p.x - c0.x).to_degrees() + 90.0;
        if shift { deg = (deg / 15.0).round() * 15.0; } else if (deg / 90.0).round() * 90.0 - deg < 2.0 && deg - (deg / 90.0).round() * 90.0 < 2.0 { deg = (deg / 90.0).round() * 90.0; }
        o.rot = norm_deg(deg);
        return;
    }
    if orig.rot == 0.0 || !orig.can_rotate() { apply_handle(o, orig, h, p, shift); return; }
    *o = orig.clone();
    let pl = rotate_pt(p, c0, -orig.rot);
    apply_handle(o, orig, h, pl, shift);
    let bb1 = o.bbox(render::text_size(o)); let c1 = bb1.center();
    let (a0, a1) = match h {
        Handle::Corner(i) => { let j = ((i + 4) % 8) as usize; (rect_handles(bb0)[j].1, rect_handles(bb1)[j].1) }
        Handle::Size => (bb0.min, bb1.min),
        _ => return,
    };
    let want = rotate_pt(a0, c0, orig.rot);
    let now = rotate_pt(a1, c1, orig.rot);
    o.translate(want - now);
}
fn apply_handle(o: &mut Obj, orig: &Obj, h: Handle, p: Pos2, shift: bool) {
    match (&mut o.kind, h) {
        (Kind::Arrow { a, b, ctrl, style }, Handle::A | Handle::B) => {
            let mid = curve_mid(*a, *ctrl, *b);
            let other = if h == Handle::A { *b } else { *a };
            let mut q = p;
            if shift { let v = p - other; let ang = (v.y.atan2(v.x) / (std::f32::consts::PI / 4.0)).round() * std::f32::consts::PI / 4.0; q = other + vec2(ang.cos(), ang.sin()) * v.length(); }
            if h == Handle::A { *a = q } else { *b = q }
            *ctrl = if style.body == Body::Curved { ctrl_from_mid(*a, mid, *b) } else { a.lerp(*b, 0.5) };
        }
        (Kind::Arrow { a, b, ctrl, .. }, Handle::Ctrl) => { *ctrl = ctrl_from_mid(*a, p, *b); }
        (Kind::Shape { rect, .. } | Kind::Blur { rect, .. } | Kind::Spotlight { rect, .. }, Handle::Corner(i)) => { *rect = move_rect_handle(Rect::from_two_pos(rect.min, rect.max), i, p); }
        (Kind::Image { quad: Some(q), .. }, Handle::ImgCorner(i)) => { q[i as usize] = p; }
        (Kind::Image { rect, img, .. }, Handle::Corner(i)) => {
            let r = move_rect_handle(Rect::from_two_pos(rect.min, rect.max), i, p);
            // corners keep the picture's proportions
            if i % 2 == 0 && !shift { let k = img.width() as f32 / img.height() as f32; let w = r.width().max(r.height() * k); let h = w / k;
                let anchor = match i { 0 => rect.max, 2 => pos2(rect.min.x, rect.max.y), 4 => rect.min, _ => pos2(rect.max.x, rect.min.y) };
                let sx = if p.x < anchor.x { -1.0 } else { 1.0 }; let sy = if p.y < anchor.y { -1.0 } else { 1.0 };
                *rect = Rect::from_two_pos(anchor, anchor + vec2(w * sx, h * sy)); } else { *rect = r; }
        }
        (Kind::Stamp { c, size, .. }, Handle::Size) => { if let Kind::Stamp { size: s0, .. } = orig.kind { let d0 = s0 * 0.75 * 1.414; let d = (p - *c).length(); *size = (s0 * d / d0).clamp(10.0, 400.0); } }
        (Kind::Text { pos, style, .. }, Handle::Size) => {
            if let Kind::Text { style: s0, .. } = &orig.kind {
                let bb = orig.bbox(render::text_size(orig));
                let k = ((p.y - bb.min.y) / bb.height().max(1.0)).clamp(0.2, 10.0);
                style.size = (s0.size * k).clamp(6.0, 400.0); let _ = pos;
            }
        }
        _ => {}
    }
}

/// One object drawn alone on a layer just big enough for it (in document pixels), and where that layer goes
/// The moving object drawn on its own. `scale` below 1 draws it smaller (the screen shows it smaller anyway);
/// `whole` keeps the parts outside the image, so it can be slid along without drawing it again.
fn live_layer(o: &Obj, doc_w: f32, doc_h: f32, scale: f32, max_side: f32, whole: bool) -> Option<(Pixmap, Rect, bool)> {
    let bb = o.bbox(render::text_size(o));
    // room for a text's glow or shadow too
    let glow = if let Kind::Text { style, .. } = &o.kind { if style.fx.effect > 0 { style.size * style.fx.effect_size * 3.0 + style.size * 0.1 } else { 0.0 } } else { 0.0 };
    let half = bb.size().length() / 2.0 + o.width * 2.0 + 24.0 + glow;
    let around = Rect::from_center_size(bb.center(), Vec2::splat(half * 2.0));
    let page = Rect::from_min_size(Pos2::ZERO, vec2(doc_w, doc_h));
    // drawing it whole costs more memory: only when it is not far bigger than the image
    let whole = whole && around.area() <= page.area() * 2.0 + 4_000_000.0;
    let area = if whole { around } else { around.intersect(page) };
    if area.width() < 1.0 || area.height() < 1.0 { return None; }
    let (x0, y0) = (area.min.x.floor(), area.min.y.floor());
    let (aw, ah) = (area.max.x.ceil() - x0, area.max.y.ceil() - y0);
    // never bigger than the screen needs, than the graphics card takes, or than about 16 million pixels
    let s = scale.min(max_side / aw.max(ah)).min((16_000_000.0 / (aw * ah)).sqrt()).clamp(0.02, 1.0);
    let (w, h) = ((aw * s).ceil() as u32, (ah * s).ceil() as u32);
    let mut pm = Pixmap::new(w.max(1), h.max(1))?;
    let mut o2 = o.clone();
    o2.translate(vec2(-x0, -y0));
    if s < 1.0 { o2.scale(s, s); }
    let mut spot = false;
    render::draw_object(&mut pm, &o2, doc_w * s, doc_h * s, &mut spot, std::slice::from_ref(&o2));
    Some((pm, Rect::from_min_size(pos2(x0, y0), vec2(aw, ah)), whole))
}

/// A length kept in pixels but typed in pixels (unit 0), centimetres (1, at `dpi`) or percent of `whole` pixels (2)
fn size_field(ui: &mut egui::Ui, px: &mut u32, unit: u8, dpi: f32, whole: u32, min: u32, max: u32) -> bool {
    let changed = match unit {
        1 => {
            let per = dpi.max(1.0) / 2.54;
            let mut cm = *px as f32 / per;
            let r = ui.add(egui::DragValue::new(&mut cm).range(min as f32 / per..=max as f32 / per).speed(0.02).max_decimals(2).suffix(" cm"));
            if r.changed() { *px = (cm * per).round() as u32; }
            r.changed()
        }
        2 => {
            let whole = whole.max(1) as f32;
            let mut pc = *px as f32 / whole * 100.0;
            let r = ui.add(egui::DragValue::new(&mut pc).range(min as f32 / whole * 100.0..=max as f32 / whole * 100.0).speed(0.2).max_decimals(1).suffix(" %"));
            if r.changed() { *px = (pc / 100.0 * whole).round() as u32; }
            r.changed()
        }
        _ => ui.add(egui::DragValue::new(px).range(min..=max).suffix(" px")).changed(),
    };
    if changed { *px = (*px).clamp(min, max); }
    changed
}

/// A file that needs a choice before it opens
#[derive(Clone)]
enum Pending {
    /// a picture so large that it may make Lamha slow
    Big { path: PathBuf, w: u32, h: u32, bytes: u64 },
    /// a PDF with more than one page: which pages to open
    Pdf { path: PathBuf, sizes: Vec<(f32, f32)> },
}
/// Pictures above this many pixels, or files above this size, get a warning before they open
const BIG_PIXELS: u64 = 30_000_000;
const BIG_BYTES: u64 = 60 * 1_048_576;
/// A smaller copy of a large picture has about this many pixels
const SMALL_COPY_PIXELS: f64 = 24_000_000.0;

/// About how many bytes `img` with `objs` drawn on it takes when saved as `ext` with `ex`.
/// A large picture is not saved whole for this (that kept one processor core busy for a long time on
/// big photos): a few bands across it, spread from top to bottom, are saved and the size scaled up.
fn estimate_size(img: &RgbaImage, objs: &[Obj], ext: &str, ex: &crate::config::Export) -> Option<u64> {
    let (w, h) = img.dimensions();
    let total = w as f64 * h as f64;
    // the size after "shrink large pictures", if that is on
    let m = w.max(h);
    let k = if ex.max_side > 0 && m > ex.max_side { ex.max_side as f64 / m as f64 } else { 1.0 };
    let out_px = total * k * k;
    const SAMPLE: f64 = 1_500_000.0;
    let bands = 8u32;
    let (sample, sample_px) = if total <= SAMPLE * 1.5 || h < bands * 8 {
        (img.clone(), total)
    } else {
        let bh = ((SAMPLE / (w as f64 * bands as f64)).ceil() as u32).max(4).min(h / bands);
        let mut out = RgbaImage::new(w, bh * bands);
        for i in 0..bands {
            let y0 = ((h - bh) as u64 * i as u64 / (bands - 1) as u64) as u32;
            image::imageops::replace(&mut out, &image::imageops::crop_imm(img, 0, y0, w, bh).to_image(), 0, (i * bh) as i64);
            // the items that reach into this band, moved with it
            if !objs.is_empty() {
                let band = Rect::from_min_size(pos2(0.0, y0 as f32), vec2(w as f32, bh as f32));
                let here: Vec<Obj> = objs.iter().filter(|o| crate::view::reach(o).intersects(band)).map(|o| { let mut o2 = o.clone(); o2.translate(vec2(0.0, -(y0 as f32))); o2 }).collect();
                if !here.is_empty() {
                    let part = image::imageops::crop_imm(&out, 0, i * bh, w, bh).to_image();
                    let mut pm = render::image_to_pixmap(&part);
                    render::draw_all(&mut pm, &here);
                    image::imageops::replace(&mut out, &render::pixmap_to_image(&pm), 0, (i * bh) as i64);
                }
            }
        }
        let px = w as f64 * (bh * bands) as f64;
        (out, px)
    };
    let sample = if objs.is_empty() || sample_px < total { sample } else {
        let mut pm = render::image_to_pixmap(&sample); render::draw_all(&mut pm, objs); render::pixmap_to_image(&pm)
    };
    // saved without shrinking: the scaling below accounts for it
    let ex0 = crate::config::Export { max_side: 0, ..*ex };
    let path = std::env::temp_dir().join(format!("lamha-size-{}.{}", std::process::id(), ext));
    let n = save_image(&sample, &path, &ex0).ok().and_then(|_| std::fs::metadata(&path).ok()).map(|m| m.len());
    let _ = std::fs::remove_file(&path);
    n.map(|n| (n as f64 * out_px / sample_px).round() as u64)
}

/// What a size estimate was worked out for
#[derive(Clone, Default, PartialEq)]
struct SizeKey { doc: usize, rev: u64, name: String, how: String }

// ====================================================================== printing
pub struct PrintUi {
    printers: Vec<String>,
    printer: usize,
    /// the printer's own settings, when its settings window was used
    devmode: Option<Vec<u8>>,
    /// 0 this image, 1 all open images, 2 the ticked ones
    which: u8,
    chosen: Vec<bool>,
    page: usize,
    thumbs: Vec<(TextureHandle, u32, u32)>,
}

impl LamhaApp {
    fn open_print(&mut self) {
        if self.docs.is_empty() { return; }
        self.finish_text();
        let (printers, def) = platform::printers();
        let printer = def.as_ref().and_then(|d| printers.iter().position(|p| p == d)).unwrap_or(0);
        // small pictures of every open image for the preview
        let mut thumbs = Vec::new();
        for (i, dv) in self.docs.iter_mut().enumerate() {
            let img = dv.doc.flatten();
            let (w, h) = img.dimensions();
            let k = (480.0 / w.max(h) as f32).min(1.0);
            let small = if k < 1.0 { image::imageops::thumbnail(&img, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1)) } else { img };
            let ci = ColorImage::from_rgba_unmultiplied([small.width() as usize, small.height() as usize], small.as_raw());
            thumbs.push((self.shared.ctx.get().unwrap().load_texture(format!("pthumb{}", i), ci, TextureOptions::LINEAR), w, h));
        }
        let n = self.docs.len();
        self.print = Some(PrintUi { printers, printer, devmode: None, which: if n > 1 { 1 } else { 0 }, chosen: vec![true; n], page: 0, thumbs });
        self.dialog = Dialog::Print;
    }
    /// Which open images are printed, in order
    fn print_list(&self) -> Vec<usize> {
        let Some(pu) = &self.print else { return Vec::new() };
        match pu.which { 0 => vec![self.active.min(self.docs.len().saturating_sub(1))], 1 => (0..self.docs.len()).collect(), _ => (0..self.docs.len()).filter(|i| pu.chosen.get(*i).copied().unwrap_or(false)).collect() }
    }
    fn print_dialog(&mut self, ctx: &egui::Context, close: &mut bool) {
        use crate::print::{SizeMode, PAPERS};
        let p = self.pal();
        if self.print.is_none() { *close = true; return; }
        let list = self.print_list();
        let mut s = self.print_last.clone();
        let mut do_print = false;
        let enter = self.dialog_enter(ctx);
        let mut do_pdf = false;
        let mut settings_window = false;
        let screen = ctx.content_rect();
        // fit a small window too: the options scroll and the preview shrinks
        let body_h = (screen.height() - 170.0).clamp(260.0, 560.0);
        egui::Window::new(egui::RichText::new(tr("Print")).font(ui::bold(15.5))).collapsible(false).resizable(false).pivot(Align2::CENTER_CENTER).default_pos(ui::spot(ctx, Align2::CENTER_CENTER, [0.0, 0.0])).constrain(true).show(ctx, |ui| {
            ui.set_width((screen.width() - 60.0).clamp(560.0, 860.0));
            let dir = if i18n::rtl() { egui::Layout::right_to_left(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) };
            let row_w = ui.available_width();
            ui.allocate_ui_with_layout(vec2(row_w, body_h), dir, |ui| {
                ui.set_max_height(body_h);
                // ---- the choices
                ui.allocate_ui(vec2(440.0, body_h), |ui| {
                    egui::ScrollArea::vertical().id_salt("print_opts").max_height(body_h).show(ui, |ui| ui::column(ui, |ui| {
                        ui.set_width(420.0);
                        let pu = self.print.as_mut().unwrap();
                        ui::section(ui, tr("Printer"), &p);
                        if pu.printers.is_empty() {
                            ui.label(egui::RichText::new(tr("No printer was found.")).color(p.danger));
                        } else {
                            ui::row(ui, |ui| {
                                let cur = pu.printers.get(pu.printer).cloned().unwrap_or_default();
                                let mut pick = pu.printer;
                                egui::ComboBox::from_id_salt("printer").selected_text(cur).width(260.0).show_ui(ui, |ui| { for (i, n) in pu.printers.iter().enumerate() { ui.selectable_value(&mut pick, i, n); } });
                                if pick != pu.printer { pu.printer = pick; pu.devmode = None; }
                                if ui.button(tr("Printer settings")).clicked() { settings_window = true; }
                            });
                        }
                        ui::section(ui, tr("Images"), &p);
                        let n = self.docs.len();
                        let mut which = pu.which;
                        ui::seg(ui, &mut which, &[(0u8, tr("This image")), (1, &i18n::trf("All open images ({})", &[&n])), (2, tr("Choose"))]);
                        if which != pu.which { pu.which = which; pu.page = 0; }
                        if pu.which == 2 {
                            for (i, d) in self.docs.iter().enumerate() {
                                if let Some(c) = pu.chosen.get_mut(i) { ui::check(ui, c, &d.doc.name); }
                            }
                        }
                        ui::section(ui, tr("Paper"), &p);
                        ui::row_wrapped(ui, |ui| {
                            egui::ComboBox::from_id_salt("paper").selected_text(PAPERS[s.paper].0).width(110.0).show_ui(ui, |ui| { for (i, pp) in PAPERS.iter().enumerate() { ui.selectable_value(&mut s.paper, i, pp.0); } });
                            ui::seg(ui, &mut s.landscape, &[(false, tr("Portrait")), (true, tr("Landscape"))]);
                        });
                        ui::row_wrapped(ui, |ui| {
                            ui.label(tr("Copies")); ui::stepper(ui, &mut s.copies, 1..=99, 1);
                            ui.add_space(10.0);
                            ui.label(tr("Margin (mm)")); ui::stepper(ui, &mut s.margin_mm, 0.0..=40.0, 1.0);
                        });
                        let poster = s.size == SizeMode::Poster;
                        if !poster {
                            ui::section(ui, tr("Layout"), &p);
                            ui::row_wrapped(ui, |ui| {
                                ui.label(tr("Images on each page")); ui::stepper(ui, &mut s.per_page, 1..=30, 1);
                            });
                            ui::row_wrapped(ui, |ui| {
                                ui.label(tr("Copies of each image")); ui::stepper(ui, &mut s.repeat, 1..=30, 1);
                            });
                            if s.per_page > 1 || s.repeat > 1 {
                                ui::seg(ui, &mut s.arrange, &[(0u8, tr("Best fit")), (1, tr("Side by side")), (2, tr("One under another"))]);
                                ui::row_wrapped(ui, |ui| { ui.label(tr("Space between (mm)")); ui::stepper(ui, &mut s.gap_mm, 0.0..=30.0, 1.0); });
                            }
                        }
                        // the longer choices fold away, with the current one in the title
                        let size_name = match s.size { SizeMode::Fit => tr("Fit"), SizeMode::Fill => tr("Fill (cut edges)"), SizeMode::HalfPage => tr("Half page"), SizeMode::QuarterPage => tr("Quarter page"), SizeMode::Actual => tr("Actual size"), SizeMode::Custom => tr("Custom"), SizeMode::Poster => tr("Poster on several pages") };
                        egui::CollapsingHeader::new(egui::RichText::new(format!("{}: {}", tr("Image size"), size_name)).strong()).id_salt("pr_size").default_open(false).show(ui, |ui| {
                            ui::seg(ui, &mut s.size, &[(SizeMode::Fit, tr("Fit")), (SizeMode::Fill, tr("Fill (cut edges)")), (SizeMode::HalfPage, tr("Half page")), (SizeMode::QuarterPage, tr("Quarter page")), (SizeMode::Actual, tr("Actual size")), (SizeMode::Custom, tr("Custom")), (SizeMode::Poster, tr("Poster on several pages"))]);
                            if s.size == SizeMode::Poster {
                                ui::row_wrapped(ui, |ui| { ui.label(tr("Pages across")); ui::stepper(ui, &mut s.poster_cols, 1..=10, 1); });
                                ui::row_wrapped(ui, |ui| { ui.label(tr("Pages down")); ui::stepper(ui, &mut s.poster_rows, 1..=10, 1); });
                                ui::row_wrapped(ui, |ui| { ui.label(tr("Overlap for gluing (mm)")); ui::stepper(ui, &mut s.poster_overlap_mm, 0.0..=30.0, 1.0); });
                            }
                            if s.size == SizeMode::Custom {
                                ui::row_wrapped(ui, |ui| { ui.label(tr("Width (cm)")); ui::stepper(ui, &mut s.custom_w_cm, 1.0..=100.0, 0.5); });
                                ui::row_wrapped(ui, |ui| { ui.label(tr("Height (cm)")); ui::stepper(ui, &mut s.custom_h_cm, 1.0..=100.0, 0.5); });
                            }
                        });
                        let sides_name = match s.duplex { 1 => tr("Both sides, long edge"), 2 => tr("Both sides, short edge"), _ => tr("One side") };
                        egui::CollapsingHeader::new(egui::RichText::new(format!("{}: {}", tr("Sides of the paper"), sides_name)).strong()).id_salt("pr_sides").default_open(false).show(ui, |ui| {
                            ui::seg(ui, &mut s.duplex, &[(0u8, tr("One side")), (1, tr("Both sides, long edge")), (2, tr("Both sides, short edge"))]);
                        });
                        egui::CollapsingHeader::new(egui::RichText::new(tr("More")).strong()).id_salt("pr_more").default_open(false).show(ui, |ui| {
                            ui::check(ui, &mut s.captions, tr("File name under each image"));
                            ui::check(ui, &mut s.cut_lines, tr("Cutting lines around each image"));
                            ui::check(ui, &mut s.gray, tr("Black and white"));
                            ui::check(ui, &mut s.header_footer, tr("File name and date at the top, page number at the bottom"));
                            ui.label(tr("Save as PDF: sharpness"));
                            ui::seg(ui, &mut s.pdf_dpi, &[(100u32, tr("Small file")), (150, tr("Medium")), (200, tr("Sharp")), (300, tr("Print quality"))]);
                        });
                    }));
                });
                ui.separator();
                // ---- the preview
                ui.vertical(|ui| {
                    let pu = self.print.as_mut().unwrap();
                    let sizes: Vec<(u32, u32)> = list.iter().map(|i| pu.thumbs.get(*i).map(|t| (t.1, t.2)).unwrap_or((1, 1))).collect();
                    let pages = crate::print::layout(&s, &sizes);
                    if pu.page >= pages.len() { pu.page = pages.len().saturating_sub(1); }
                    let (pw, ph) = s.page_mm();
                    let pv_w = (ui.available_width() - 10.0).clamp(160.0, 380.0);
                    let pv_h = body_h - 40.0;
                    let k = ((pv_w - 20.0) / pw).min((pv_h - 20.0) / ph);
                    let (rect, _) = ui.allocate_exact_size(vec2(pv_w, pv_h), Sense::hover());
                    let page_r = Rect::from_center_size(rect.center(), vec2(pw * k, ph * k));
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(page_r.translate(vec2(0.0, 3.0)), 2.0, Color32::from_black_alpha(50));
                    painter.rect_filled(page_r, 2.0, Color32::WHITE);
                    let mm = |q: Pos2| pos2(page_r.min.x + q.x * k, page_r.min.y + q.y * k);
                    if let Some(page) = pages.get(pu.page) {
                        for pl in page {
                            let Some(&doc_i) = list.get(pl.image) else { continue };
                            let Some((t, _, _)) = pu.thumbs.get(doc_i) else { continue };
                            let tint = if s.gray { Color32::from_gray(255) } else { Color32::WHITE };
                            painter.image(t.id(), Rect::from_min_max(mm(pl.dest.min), mm(pl.dest.max)), pl.src, tint);
                            if s.cut_lines { painter.rect_stroke(Rect::from_min_max(mm(pl.cell.min), mm(pl.cell.max)), 0.0, Stroke::new(1.0_f32, Color32::from_gray(170)), StrokeKind::Inside); }
                            if s.captions && s.size != SizeMode::Poster {
                                let name = self.docs.get(doc_i).map(|d| d.doc.name.clone()).unwrap_or_default();
                                painter.text(pos2((mm(pl.cell.min).x + mm(pl.cell.max).x) / 2.0, mm(pl.cell.max).y - 2.0), Align2::CENTER_BOTTOM, name, FontId::proportional(9.0), Color32::from_gray(80));
                            }
                        }
                    }
                    if s.header_footer {
                        let m = s.margin_mm;
                        let t = if list.len() == 1 { self.docs.get(list[0]).map(|d| d.doc.name.clone()).unwrap_or_default() } else { "Lamha".into() };
                        painter.text(mm(pos2(m, m)), Align2::LEFT_TOP, t, FontId::proportional(8.0), Color32::from_gray(90));
                        painter.text(mm(pos2(pw - m, m)), Align2::RIGHT_TOP, &platform::stamp()[..10], FontId::proportional(8.0), Color32::from_gray(90));
                        painter.text(mm(pos2(pw / 2.0, ph - m)), Align2::CENTER_BOTTOM, format!("{} / {}", pu.page + 1, pages.len().max(1)), FontId::proportional(8.0), Color32::from_gray(90));
                    }
                    ui.horizontal(|ui| {
                        let total = pages.len().max(1);
                        if ui.add_enabled(pu.page > 0, egui::Button::new("<")).clicked() { pu.page -= 1; }
                        ui.label(i18n::trf("Page {} of {}", &[&(pu.page + 1), &total]));
                        if ui.add_enabled(pu.page + 1 < total, egui::Button::new(">")).clicked() { pu.page += 1; }
                        ui.label(egui::RichText::new(i18n::trf("Sheets to print: {}", &[&(total as u32 * s.copies)])).color(p.text2));
                    });
                });
            });
            ui.add_space(6.0);
            ui::row(ui, |ui| {
                let can = !list.is_empty() && !self.print.as_ref().map(|p| p.printers.is_empty()).unwrap_or(true);
                if ui::primary_key(ui, tr("Print"), &p, enter, can) { do_print = true; }
                if ui.add_enabled(!list.is_empty(), egui::Button::image_and_text(self.icon("i_saveas", 16.0), tr("Save as PDF")).min_size(vec2(0.0, 30.0))).on_hover_text(tr("The same pages, as a PDF file")).clicked() { do_pdf = true; }
                if ui::cancel_key(ui, tr("Cancel")).clicked() { *close = true; }
            });
        });
        if s != self.print_last { self.print_last = s.clone(); }
        if settings_window {
            if let Some(pu) = self.print.as_mut() {
                if let Some(name) = pu.printers.get(pu.printer).cloned() {
                    if let Some((dm, land, paper, copies)) = platform::printer_settings_window(&self.shared, &name, &s, pu.devmode.as_deref()) {
                        pu.devmode = Some(dm);
                        self.print_last.landscape = land;
                        self.print_last.copies = copies;
                        if let Some(i) = PAPERS.iter().position(|p| p.3 == paper) { self.print_last.paper = i; }
                    }
                }
            }
        }
        if do_pdf {
            let s_dir = self.shared.settings.lock().unwrap().save_dir.clone();
            let base = if list.len() == 1 { self.docs[list[0]].doc.name.clone() } else { format!("Lamha_{}", platform::stamp()) };
            if let Some(path) = rfd::FileDialog::new().set_directory(&s_dir).set_file_name(format!("{}_print.pdf", base)).add_filter("PDF", &["pdf"]).save_file() {
                let imgs: Vec<(RgbaImage, String)> = list.iter().map(|&i| { let d = &mut self.docs[i]; (d.doc.flatten(), d.doc.name.clone()) }).collect();
                let sh = self.shared.clone();
                let s2 = s.clone();
                let pdf_q = self.shared.settings.lock().unwrap().pdf_quality;
                std::thread::spawn(move || {
                    let refs: Vec<(&RgbaImage, String)> = imgs.iter().map(|(i, n)| (i, n.clone())).collect();
                    let sizes: Vec<(u32, u32)> = imgs.iter().map(|(i, _)| i.dimensions()).collect();
                    let pages = crate::print::layout(&s2, &sizes);
                    let title = if refs.len() == 1 { refs[0].1.clone() } else { "Lamha".to_string() };
                    let date = platform::stamp()[..10].to_string();
                    let (pw, ph) = s2.page_mm();
                    let total = pages.len();
                    let drawn: Vec<RgbaImage> = pages.iter().enumerate().map(|(i, pg)| crate::print::render_page(&s2, pg, &refs, s2.pdf_dpi.clamp(72, 600) as f32, i + 1, total, &title, &date)).collect();
                    let sized: Vec<(&RgbaImage, f32, f32)> = drawn.iter().map(|d| (d, pw / 25.4 * 72.0, ph / 25.4 * 72.0)).collect();
                    match crate::pdf::write_pdf_sized_q(&path, &sized, pdf_q) {
                        Ok(()) => { crate::config::recent_add(&path); sh.toast(i18n::trf("Saved {} pages as PDF", &[&total])); platform::reveal_file(&path); }
                        Err(e) => sh.toast(i18n::trf("Could not save: {}", &[&e])),
                    }
                });
                *close = true;
            }
        }
        if do_print {
            let pu = self.print.as_ref().unwrap();
            let name = pu.printers.get(pu.printer).cloned().unwrap_or_default();
            let devmode = pu.devmode.clone();
            let mut images = Vec::new();
            for &i in &list { let dv = &mut self.docs[i]; let img = dv.doc.flatten(); let (w, h) = img.dimensions(); images.push((img.into_raw(), w, h, dv.doc.name.clone())); }
            let sizes: Vec<(u32, u32)> = images.iter().map(|i| (i.1, i.2)).collect();
            let pages = crate::print::layout(&s, &sizes);
            let title = if images.len() == 1 { images[0].3.clone() } else { "Lamha".into() };
            let sh = self.shared.clone();
            let count = pages.len();
            std::thread::spawn(move || {
                match platform::print_pages(&name, &s, devmode.as_deref(), &pages, &images, &title) {
                    Ok(()) => sh.toast(i18n::trf("Sent {} pages to the printer", &[&count])),
                    Err(e) => sh.toast(format!("{} {}", i18n::raw("Printing did not work:"), e)),
                }
            });
            *close = true;
        }
        if *close { self.print = None; }
    }
}

// ====================================================================== the guide
impl LamhaApp {
    fn help_dialog(&mut self, ctx: &egui::Context, close: &mut bool) {
        use crate::help::TOPICS;
        let p = self.pal();
        let ar = i18n::is_ar();
        let title = |t: &crate::help::Topic| if ar { i18n::vis(t.ar) } else { t.en.to_string() };
        let mut open = true;
        let screen = ctx.content_rect();
        egui::Window::new(egui::RichText::new(tr("How to use Lamha")).font(ui::bold(15.5))).open(&mut open).collapsible(false).resizable(false)
            .pivot(Align2::CENTER_CENTER).default_pos(ui::spot(ctx, Align2::CENTER_CENTER, [0.0, 0.0])).constrain(true).fixed_size(vec2((screen.width() - 80.0).clamp(420.0, 900.0), (screen.height() - 140.0).clamp(300.0, 620.0))).show(ctx, |ui| {
            let h = ui.available_height();
            ui.horizontal(|ui| {
                ui.add(self.icon("i_help", 16.0));
                ui.add(egui::TextEdit::singleline(&mut self.help_find).hint_text(tr("Search the guide")).desired_width(260.0));
                if !self.help_find.is_empty() && ui.small_button("x").clicked() { self.help_find.clear(); }
            });
            ui.add_space(4.0);
            let find = self.help_find.trim().to_lowercase();
            let dir = if i18n::rtl() { egui::Layout::right_to_left(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) };
            ui.with_layout(dir, |ui| {
                // topics
                if find.is_empty() {
                    let col = egui::Layout::top_down(if i18n::rtl() { egui::Align::Max } else { egui::Align::Min });
                    ui.allocate_ui_with_layout(vec2(210.0, h - 40.0), col, |ui| {
                        egui::ScrollArea::vertical().id_salt("help_topics").show(ui, |ui| ui.with_layout(col, |ui| {
                            ui.set_width(200.0);
                            for (i, t) in TOPICS.iter().enumerate() {
                                let b = egui::Button::new(title(t)).selected(self.help_topic == i).frame_when_inactive(false).min_size(vec2(200.0, 28.0));
                                if ui.add(b).clicked() { self.help_topic = i; }
                            }
                        }));
                    });
                    ui.separator();
                }
                // the text
                let col = egui::Layout::top_down(if i18n::rtl() { egui::Align::Max } else { egui::Align::Min });
                let w = ui.available_width();
                ui.allocate_ui_with_layout(vec2(w, h - 40.0), col, |ui| {
                    egui::ScrollArea::vertical().id_salt(("help_text", self.help_topic, find.is_empty())).max_height(h - 40.0).show(ui, |ui| ui.with_layout(col, |ui| {
                        ui.set_width(w - 16.0);
                        let show = |ui: &mut egui::Ui, t: &crate::help::Topic, lines: Vec<&(&str, &str)>| {
                            ui.label(egui::RichText::new(title(t)).font(ui::bold(16.0)).color(p.accent));
                            ui.add_space(4.0);
                            for (en, a) in lines {
                                ui::para_text(ui, &format!("•  {}", if ar { *a } else { *en }), p.text);
                                ui.add_space(5.0);
                            }
                            ui.add_space(8.0);
                        };
                        if find.is_empty() {
                            let t = &TOPICS[self.help_topic.min(TOPICS.len() - 1)];
                            show(ui, t, t.lines.iter().collect());
                        } else {
                            let mut any = false;
                            for t in TOPICS {
                                let hit = |x: &str| x.to_lowercase().contains(&find);
                                let lines: Vec<_> = t.lines.iter().filter(|(e, a)| hit(e) || hit(a) || hit(t.en) || hit(t.ar)).collect();
                                if !lines.is_empty() { any = true; show(ui, t, lines); }
                            }
                            if !any { ui.label(egui::RichText::new(tr("Nothing matches your search.")).color(p.text2)); }
                        }
                    }));
                });
            });
        });
        if !open { *close = true; }
    }
}

#[cfg(test)]
mod size_tests {
    #[test]
    fn estimate_is_close() {
        // a photo-like picture: smooth colour with some noise and hard shapes
        let (w, h) = (3000u32, 2400u32);
        let mut seed = 7u32;
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
            let n = (seed >> 24) as u8 / 8;
            let inside = (x / 300 + y / 300) % 3 == 0;
            let r = ((x * 255 / w) as u8).wrapping_add(n); let g = ((y * 255 / h) as u8).wrapping_add(n);
            image::Rgba(if inside { [20, 30, 40, 255] } else { [r, g, 128, 255] })
        });
        for ext in ["png", "jpg"] {
            let ex = crate::config::Export { jpg_q: 90, pdf_q: 0, max_side: 0, png_small: false };
            let est = super::estimate_size(&img, &[], ext, &ex).unwrap() as f64;
            let path = std::env::temp_dir().join(format!("lamha-size-test.{}", ext));
            super::save_image(&img, &path, &ex).unwrap();
            let real = std::fs::metadata(&path).unwrap().len() as f64;
            let _ = std::fs::remove_file(&path);
            assert!((est / real - 1.0).abs() < 0.3, "{}: estimate {} real {}", ext, est, real);
        }
    }
}
