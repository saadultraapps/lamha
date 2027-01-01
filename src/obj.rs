//! Annotation objects drawn on top of an image.
use eframe::egui::{pos2, Pos2, Rect, Vec2};
use image::RgbaImage;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rgba(pub [u8; 4]);
impl Rgba {
    pub const RED: Rgba = Rgba([255, 59, 48, 255]);
    pub const WHITE: Rgba = Rgba([255, 255, 255, 255]);
    pub const BLACK: Rgba = Rgba([0, 0, 0, 255]);
    pub fn with_alpha(self, a: f32) -> Rgba { Rgba([self.0[0], self.0[1], self.0[2], (self.0[3] as f32 * a).round().clamp(0.0, 255.0) as u8]) }
    pub fn luma(self) -> f32 { (0.299 * self.0[0] as f32 + 0.587 * self.0[1] as f32 + 0.114 * self.0[2] as f32) / 255.0 }
    /// readable text colour on top of this colour
    pub fn contrast(self) -> Rgba { if self.luma() > 0.62 { Rgba([20, 20, 20, 255]) } else { Rgba::WHITE } }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Head { None, Filled, Open, Hollow, Dot, Diamond, Bar }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Body { Straight, Curved, Tapered }

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ArrowStyle { pub start: Head, pub end: Head, pub body: Body }

/// Ready made arrow styles shown in the panel
pub const ARROW_PRESETS: &[(&str, ArrowStyle)] = &[
    ("Classic", ArrowStyle { start: Head::None, end: Head::Filled, body: Body::Straight }),
    ("Tapered", ArrowStyle { start: Head::None, end: Head::Filled, body: Body::Tapered }),
    ("Open", ArrowStyle { start: Head::None, end: Head::Open, body: Body::Straight }),
    ("Hollow", ArrowStyle { start: Head::None, end: Head::Hollow, body: Body::Straight }),
    ("Double", ArrowStyle { start: Head::Filled, end: Head::Filled, body: Body::Straight }),
    ("Double open", ArrowStyle { start: Head::Open, end: Head::Open, body: Body::Straight }),
    ("Curved", ArrowStyle { start: Head::None, end: Head::Filled, body: Body::Curved }),
    ("Curved double", ArrowStyle { start: Head::Filled, end: Head::Filled, body: Body::Curved }),
    ("Dot end", ArrowStyle { start: Head::None, end: Head::Dot, body: Body::Straight }),
    ("Dot to arrow", ArrowStyle { start: Head::Dot, end: Head::Filled, body: Body::Straight }),
    ("Diamond", ArrowStyle { start: Head::None, end: Head::Diamond, body: Body::Straight }),
    ("Dimension", ArrowStyle { start: Head::Bar, end: Head::Bar, body: Body::Straight }),
    ("Bar to arrow", ArrowStyle { start: Head::Bar, end: Head::Filled, body: Body::Straight }),
    ("Line", ArrowStyle { start: Head::None, end: Head::None, body: Body::Straight }),
    ("Curve", ArrowStyle { start: Head::None, end: Head::None, body: Body::Curved }),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ShapeKind {
    Rect, RoundRect, Ellipse, Triangle, RightTriangle, Diamond, Pentagon, Hexagon, Octagon,
    Star, Star4, Burst, Heart, Bubble, RoundBubble, Cloud, Cross, Check, Parallelogram, Trapezoid,
    BlockArrowRight, BlockArrowLeft, BlockArrowUp, BlockArrowDown, DoubleBlockArrow, Chevron, NoSign, Frame, Cylinder, Bracket,
}
pub const SHAPES: &[(&str, ShapeKind)] = &[
    ("Rectangle", ShapeKind::Rect), ("Rounded", ShapeKind::RoundRect), ("Ellipse", ShapeKind::Ellipse),
    ("Triangle", ShapeKind::Triangle), ("Right triangle", ShapeKind::RightTriangle), ("Diamond", ShapeKind::Diamond),
    ("Pentagon", ShapeKind::Pentagon), ("Hexagon", ShapeKind::Hexagon), ("Octagon", ShapeKind::Octagon),
    ("Star", ShapeKind::Star), ("4-point star", ShapeKind::Star4), ("Burst", ShapeKind::Burst),
    ("Heart", ShapeKind::Heart), ("Speech bubble", ShapeKind::Bubble), ("Round bubble", ShapeKind::RoundBubble),
    ("Cloud", ShapeKind::Cloud), ("Plus", ShapeKind::Cross), ("Check", ShapeKind::Check),
    ("Parallelogram", ShapeKind::Parallelogram), ("Trapezoid", ShapeKind::Trapezoid),
    ("Arrow right", ShapeKind::BlockArrowRight), ("Arrow left", ShapeKind::BlockArrowLeft),
    ("Arrow up", ShapeKind::BlockArrowUp), ("Arrow down", ShapeKind::BlockArrowDown),
    ("Two-way arrow", ShapeKind::DoubleBlockArrow), ("Chevron", ShapeKind::Chevron), ("No sign", ShapeKind::NoSign),
    ("Frame", ShapeKind::Frame), ("Cylinder", ShapeKind::Cylinder), ("Bracket", ShapeKind::Bracket),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum StampShape { Circle, Rounded, Square, Diamond, Hexagon, Octagon, Star, Pin, Bubble, Shield, Triangle, Tag }
pub const STAMP_SHAPES: &[(&str, StampShape)] = &[
    ("Circle", StampShape::Circle), ("Rounded", StampShape::Rounded), ("Square", StampShape::Square), ("Diamond", StampShape::Diamond),
    ("Hexagon", StampShape::Hexagon), ("Octagon", StampShape::Octagon), ("Star", StampShape::Star), ("Pin", StampShape::Pin),
    ("Bubble", StampShape::Bubble), ("Shield", StampShape::Shield), ("Triangle", StampShape::Triangle), ("Tag", StampShape::Tag),
];
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum StampStyle { Solid, Ring, Outline }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum NumFmt { Digits, Arabic, Upper, Lower, Abjad, Roman }
pub const NUM_FORMATS: &[(&str, NumFmt)] = &[
    ("1 2 3", NumFmt::Digits), ("١ ٢ ٣", NumFmt::Arabic), ("A B C", NumFmt::Upper), ("a b c", NumFmt::Lower), ("أ ب ج", NumFmt::Abjad), ("I II III", NumFmt::Roman),
];

pub fn format_number(n: u32, f: NumFmt) -> String {
    fn letters(mut n: u32, alpha: &[char]) -> String {
        let mut s = Vec::new(); let len = alpha.len() as u32; n = n.max(1);
        while n > 0 { n -= 1; s.push(alpha[(n % len) as usize]); n /= len; }
        s.iter().rev().collect()
    }
    match f {
        NumFmt::Digits => n.to_string(),
        NumFmt::Arabic => n.to_string().chars().map(|c| char::from_u32(0x0660 + c.to_digit(10).unwrap()).unwrap()).collect(),
        NumFmt::Upper => letters(n, &('A'..='Z').collect::<Vec<_>>()),
        NumFmt::Lower => letters(n, &('a'..='z').collect::<Vec<_>>()),
        NumFmt::Abjad => letters(n, &"أبجدهوزحطيكلمنسعفصقرشتثخذضظغ".chars().collect::<Vec<_>>()),
        NumFmt::Roman => {
            let t = [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
            let mut s = String::new(); let mut n = n.max(1);
            for (v, r) in t { while n >= v { s.push_str(r); n -= v; } }
            s
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct TextStyle {
    pub size: f32, pub font: String, pub bold: bool,
    /// fill behind the text, its alpha is the fill's see-through level
    pub bg: Option<Rgba>,
    pub outline: bool,
    /// outline colour (None: black or white, whichever stands out) and thickness as a share of the size
    pub outline_color: Option<Rgba>, pub outline_w: f32,
    /// a frame around the text: a shape or a speech bubble
    pub frame: Option<ShapeKind>, pub frame_color: Rgba, pub frame_w: f32,
    /// alignment, spacing, glow or shadow, two-colour letters, bubble tail side
    pub fx: TextFx,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TextFx {
    /// 0 by the writing direction, 1 left, 2 centre, 3 right
    pub align: u8,
    /// extra space between letters (between words in Arabic), as a share of the size
    pub letter: f32,
    /// line height as a multiple of the normal one
    pub line: f32,
    /// 0 none, 1 glow around the letters, 2 soft shadow
    pub effect: u8, pub effect_color: Rgba, pub effect_size: f32,
    /// letters go from the text colour at the top to this colour at the bottom
    pub gradient: Option<Rgba>,
    /// speech bubble tail: 0 bottom left, 1 bottom right, 2 top left, 3 top right
    pub tail: u8,
}
impl Default for TextFx {
    fn default() -> Self { TextFx { align: 0, letter: 0.0, line: 1.0, effect: 0, effect_color: Rgba([255, 214, 0, 255]), effect_size: 0.25, gradient: None, tail: 0 } }
}
impl TextStyle {
    pub fn plain(size: f32, font: String, bold: bool, bg: Option<Rgba>, outline: bool) -> TextStyle {
        TextStyle { size, font, bold, bg, outline, outline_color: None, outline_w: 0.12, frame: None, frame_color: Rgba::BLACK, frame_w: 3.0, fx: TextFx::default() }
    }
}
/// Frames offered around a text
pub const TEXT_FRAMES: &[ShapeKind] = &[ShapeKind::Rect, ShapeKind::RoundRect, ShapeKind::Ellipse, ShapeKind::Bubble, ShapeKind::RoundBubble, ShapeKind::Cloud, ShapeKind::Hexagon, ShapeKind::Parallelogram];

#[derive(Clone, PartialEq)]
pub enum Kind {
    Arrow { a: Pos2, b: Pos2, ctrl: Pos2, style: ArrowStyle },
    Shape { rect: Rect, shape: ShapeKind, fill: Option<Rgba> },
    Pen { pts: Vec<Pos2>, highlighter: bool },
    Text { pos: Pos2, text: String, style: TextStyle },
    Stamp { c: Pos2, num: u32, fmt: NumFmt, shape: StampShape, style: StampStyle, size: f32 },
    Blur { rect: Rect, strength: f32, pixelate: bool },
    Spotlight { rect: Rect, ellipse: bool, dim: f32 },
    /// `quad`: corners dragged freely (top-left, top-right, bottom-right, bottom-left)
    Image { img: Arc<RgbaImage>, rect: Rect, quad: Option<[Pos2; 4]> },
}

#[derive(Clone, PartialEq)]
pub struct Obj { pub id: u64, pub kind: Kind, pub color: Rgba, pub width: f32, pub dashed: bool, pub shadow: bool, pub opacity: f32, /** degrees, around the bbox centre */ pub rot: f32 }

impl Obj {
    /// Bounding rectangle in image coordinates (text uses the cached layout size)
    pub fn bbox(&self, text_size: Option<Vec2>) -> Rect {
        let pad = self.width / 2.0;
        match &self.kind {
            Kind::Arrow { a, b, ctrl, style } => {
                let mut r = Rect::from_two_pos(*a, *b);
                if style.body == Body::Curved { r = r.union(Rect::from_center_size(curve_mid(*a, *ctrl, *b), Vec2::splat(1.0))); }
                r.expand(pad + self.width * 2.0)
            }
            Kind::Shape { rect, .. } => rect.expand(pad),
            Kind::Pen { pts, .. } => {
                let mut r = Rect::NOTHING;
                for p in pts { r.extend_with(*p); }
                r.expand(pad)
            }
            Kind::Text { pos, .. } => {
                let s = text_size.unwrap_or(Vec2::new(40.0, 20.0));
                if self.rtl_text() { Rect::from_min_size(pos2(pos.x - s.x, pos.y), s) } else { Rect::from_min_size(*pos, s) }
            }
            Kind::Stamp { c, size, .. } => Rect::from_center_size(*c, Vec2::splat(*size * 1.5)),
            Kind::Image { quad: Some(q), .. } => { let mut r = Rect::NOTHING; for p in q { r.extend_with(*p); } r }
            Kind::Blur { rect, .. } | Kind::Spotlight { rect, .. } | Kind::Image { rect, .. } => *rect,
        }
    }
    pub fn rtl_text(&self) -> bool {
        if let Kind::Text { text, .. } = &self.kind { crate::text::is_rtl(text) } else { false }
    }
    pub fn translate(&mut self, d: Vec2) {
        match &mut self.kind {
            Kind::Arrow { a, b, ctrl, .. } => { *a += d; *b += d; *ctrl += d; }
            Kind::Image { rect, quad, .. } => { *rect = rect.translate(d); if let Some(q) = quad { for p in q.iter_mut() { *p += d; } } }
            Kind::Shape { rect, .. } | Kind::Blur { rect, .. } | Kind::Spotlight { rect, .. } => *rect = rect.translate(d),
            Kind::Pen { pts, .. } => pts.iter_mut().for_each(|p| *p += d),
            Kind::Text { pos, .. } => *pos += d,
            Kind::Stamp { c, .. } => *c += d,
        }
    }
    /// Scale around the origin (used by resize)
    pub fn scale(&mut self, sx: f32, sy: f32) {
        let s = |p: &mut Pos2| { p.x *= sx; p.y *= sy; };
        let sr = |r: &mut Rect| { *r = Rect::from_min_max(pos2(r.min.x * sx, r.min.y * sy), pos2(r.max.x * sx, r.max.y * sy)); };
        let avg = (sx + sy) / 2.0;
        self.width *= avg;
        match &mut self.kind {
            Kind::Arrow { a, b, ctrl, .. } => { s(a); s(b); s(ctrl); }
            Kind::Image { rect, quad, .. } => { sr(rect); if let Some(q) = quad { for p in q.iter_mut() { s(p); } } }
            Kind::Shape { rect, .. } | Kind::Blur { rect, .. } | Kind::Spotlight { rect, .. } => sr(rect),
            Kind::Pen { pts, .. } => pts.iter_mut().for_each(s),
            Kind::Text { pos, style, .. } => { s(pos); style.size *= avg; }
            Kind::Stamp { c, size, .. } => { s(c); *size *= avg; }
        }
        if let Kind::Blur { strength, .. } = &mut self.kind { *strength *= avg; }
    }
    pub fn can_rotate(&self) -> bool { matches!(self.kind, Kind::Shape { .. } | Kind::Text { .. } | Kind::Image { quad: None, .. } | Kind::Stamp { .. }) }
    pub fn kind_name(&self) -> &'static str {
        match &self.kind {
            Kind::Arrow { .. } => "arrow", Kind::Shape { .. } => "shape", Kind::Pen { highlighter: true, .. } => "highlighter",
            Kind::Pen { .. } => "pen", Kind::Text { .. } => "text", Kind::Stamp { .. } => "stamp",
            Kind::Blur { pixelate: true, .. } => "pixelate", Kind::Blur { .. } => "blur", Kind::Spotlight { .. } => "spotlight", Kind::Image { .. } => "image",
        }
    }
}

/// point on the quadratic curve at t = 0.5 (the control handle is placed there)
pub fn curve_mid(a: Pos2, c: Pos2, b: Pos2) -> Pos2 { pos2(0.25 * a.x + 0.5 * c.x + 0.25 * b.x, 0.25 * a.y + 0.5 * c.y + 0.25 * b.y) }
/// quadratic control point that makes the curve pass through `mid` at t = 0.5
pub fn ctrl_from_mid(a: Pos2, mid: Pos2, b: Pos2) -> Pos2 { pos2(2.0 * mid.x - 0.5 * (a.x + b.x), 2.0 * mid.y - 0.5 * (a.y + b.y)) }

pub fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a; let l2 = ab.length_sq();
    if l2 < 1e-6 { return (p - a).length(); }
    let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

/// rotate p around c by deg degrees (clockwise on screen, y down)
pub fn rotate_pt(p: Pos2, c: Pos2, deg: f32) -> Pos2 {
    if deg == 0.0 { return p; }
    let (s, co) = deg.to_radians().sin_cos();
    let v = p - c;
    pos2(c.x + v.x * co - v.y * s, c.y + v.x * s + v.y * co)
}
