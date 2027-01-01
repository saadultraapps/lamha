//! Page layout for printing: which image goes where on which page. Shared by the preview and the printer.
use eframe::egui::{pos2, vec2, Rect};

/// Paper sizes in millimetres, with the number Windows uses for each
pub const PAPERS: &[(&str, f32, f32, i16)] = &[
    ("A4", 210.0, 297.0, 9), ("A3", 297.0, 420.0, 8), ("A5", 148.0, 210.0, 11), ("Letter", 215.9, 279.4, 1), ("Legal", 215.9, 355.6, 5),
];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SizeMode {
    /// the whole image, as large as its place allows
    Fit,
    /// its place filled completely, edges cut off where needed
    Fill,
    /// half or a quarter of the page, whatever the number per page
    HalfPage,
    QuarterPage,
    /// a width and height in centimetres (the image keeps its shape inside it)
    Custom,
    /// as big as it is on the screen (96 pixels to the inch)
    Actual,
    /// one image made big across several pages (columns by rows), to join after printing
    Poster,
}

#[derive(Clone, PartialEq, Debug)]
pub struct PrintSettings {
    pub paper: usize,
    pub landscape: bool,
    pub copies: u32,
    pub per_page: u32,
    /// 0 the grid that fits best, 1 all side by side, 2 all one under another
    pub arrange: u8,
    /// how many times each image is printed (filling places on the page)
    pub repeat: u32,
    /// dots per inch for "Save as PDF"
    pub pdf_dpi: u32,
    pub size: SizeMode,
    pub custom_w_cm: f32,
    pub custom_h_cm: f32,
    pub margin_mm: f32,
    pub gap_mm: f32,
    pub captions: bool,
    pub cut_lines: bool,
    pub gray: bool,
    /// the file name and date at the top, the page number at the bottom
    pub header_footer: bool,
    /// 0 one side, 1 both sides turning on the long edge, 2 on the short edge
    pub duplex: u8,
    /// pages across and down for a poster
    pub poster_cols: u32,
    pub poster_rows: u32,
    /// how much each poster page repeats of its neighbour, to glue them (mm)
    pub poster_overlap_mm: f32,
}

impl Default for PrintSettings {
    fn default() -> Self {
        PrintSettings { paper: 0, landscape: false, copies: 1, per_page: 1, arrange: 0, repeat: 1, pdf_dpi: 150, size: SizeMode::Fit, custom_w_cm: 10.0, custom_h_cm: 7.5,
            margin_mm: 10.0, gap_mm: 5.0, captions: false, cut_lines: false, gray: false,
            header_footer: false, duplex: 0, poster_cols: 2, poster_rows: 2, poster_overlap_mm: 5.0 }
    }
}

/// One image on a page. All in millimetres from the page's top-left corner.
#[derive(Clone, Debug)]
pub struct Placed {
    pub image: usize,
    /// the image's whole place (for captions and cut lines)
    pub cell: Rect,
    /// where the picture itself is printed
    pub dest: Rect,
    /// which part of the picture is printed, as fractions of its width and height (0..1)
    pub src: Rect,
}

impl PrintSettings {
    pub fn page_mm(&self) -> (f32, f32) {
        let (_, w, h, _) = PAPERS[self.paper.min(PAPERS.len() - 1)];
        if self.landscape { (h, w) } else { (w, h) }
    }
    /// Columns and rows of places on one page
    pub fn grid(&self) -> (u32, u32) {
        let n = self.per_page.max(1);
        match self.arrange {
            1 => (n, 1),
            2 => (1, n),
            _ => {
                // the grid whose places come closest to the usual shape of a picture (a bit wider than tall)
                let a = print_area(self);
                let mut best = (1, n); let mut score = f32::MAX;
                for c in 1..=n {
                    let r = n.div_ceil(c);
                    if (c - 1) * r >= n { continue; }
                    let cell = (a.width() / c as f32) / (a.height() / r as f32);
                    let waste = (c * r - n) as f32 * 0.6;
                    let sc = (cell.ln() - 1.4f32.ln()).abs() + waste;
                    if sc < score { score = sc; best = (c, r); }
                }
                best
            }
        }
    }
}

/// Lay out the given images (width and height in pixels, and whether a caption goes under each) on pages
/// The part of the page that images may use
pub fn print_area(s: &PrintSettings) -> Rect {
    let (pw, ph) = s.page_mm();
    let m = s.margin_mm.clamp(0.0, pw.min(ph) / 3.0);
    let hf = if s.header_footer { HEADER_MM } else { 0.0 };
    Rect::from_min_max(pos2(m, m + hf), pos2(pw - m, ph - m - hf))
}
/// Room kept at the top and bottom for the header and footer
pub const HEADER_MM: f32 = 8.0;

pub fn layout(s: &PrintSettings, sizes: &[(u32, u32)]) -> Vec<Vec<Placed>> {
    let area = print_area(s);
    // each image as many times as asked, one after another
    let rep = s.repeat.clamp(1, 100) as usize;
    let order: Vec<usize> = (0..sizes.len()).flat_map(|i| std::iter::repeat_n(i, rep)).collect();
    let sizes: Vec<(u32, u32)> = order.iter().map(|&i| sizes[i]).collect();
    let sizes = &sizes[..];
    if s.size == SizeMode::Poster { return poster(s, area, sizes, &order); }

    let (cols, rows) = s.grid();
    let per = (cols * rows) as usize;
    let gap = s.gap_mm.max(0.0);
    let cw = (area.width() - gap * (cols as f32 - 1.0)) / cols as f32;
    let ch = (area.height() - gap * (rows as f32 - 1.0)) / rows as f32;
    let cap_h = if s.captions { 6.0 } else { 0.0 };
    let mut pages = Vec::new();
    for (chunk_i, chunk) in sizes.chunks(per.max(1)).enumerate() {
        let mut page = Vec::new();
        for (k, &(iw, ih)) in chunk.iter().enumerate() {
            let (col, row) = ((k as u32) % cols, (k as u32) / cols);
            let cell = Rect::from_min_size(pos2(area.min.x + col as f32 * (cw + gap), area.min.y + row as f32 * (ch + gap)), vec2(cw, ch));
            let room = Rect::from_min_max(cell.min, pos2(cell.max.x, (cell.max.y - cap_h).max(cell.min.y + 1.0)));
            let (iw, ih) = (iw.max(1) as f32, ih.max(1) as f32);
            // the box the picture must fit in
            let target = match s.size {
                SizeMode::Fit | SizeMode::Fill | SizeMode::Poster => room.size(),
                SizeMode::HalfPage => if area.width() >= area.height() { vec2(area.width() / 2.0, area.height()) } else { vec2(area.width(), area.height() / 2.0) },
                SizeMode::QuarterPage => vec2(area.width() / 2.0, area.height() / 2.0),
                SizeMode::Custom => vec2(s.custom_w_cm * 10.0, s.custom_h_cm * 10.0),
                SizeMode::Actual => vec2(iw / 96.0 * 25.4, ih / 96.0 * 25.4),
            };
            // never bigger than its place
            let target = vec2(target.x.min(room.width()), target.y.min(room.height()));
            let (dest, src) = if s.size == SizeMode::Fill {
                // fill the place: cut the longer side of the picture
                let k = (target.x / iw).max(target.y / ih);
                let (sw, sh) = ((target.x / k) / iw, (target.y / k) / ih);
                (Rect::from_center_size(room.center(), target), Rect::from_center_size(pos2(0.5, 0.5), vec2(sw, sh)))
            } else {
                let k = (target.x / iw).min(target.y / ih);
                let size = vec2(iw * k, ih * k);
                // centred in its place, or at the top when it is a part of the page
                let c = if matches!(s.size, SizeMode::HalfPage | SizeMode::QuarterPage | SizeMode::Custom | SizeMode::Actual) && per == 1 {
                    pos2(room.center().x, room.min.y + size.y / 2.0)
                } else { room.center() };
                (Rect::from_center_size(c, size), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)))
            };
            page.push(Placed { image: order[chunk_i * per + k], cell, dest, src });
        }
        pages.push(page);
    }
    pages
}

/// Each image spread over columns x rows pages, as big as that allows, each page showing its own part
fn poster(s: &PrintSettings, area: Rect, sizes: &[(u32, u32)], order: &[usize]) -> Vec<Vec<Placed>> {
    let (cols, rows) = (s.poster_cols.clamp(1, 10), s.poster_rows.clamp(1, 10));
    let ov = s.poster_overlap_mm.clamp(0.0, area.width().min(area.height()) / 3.0);
    // every page after the first repeats `ov` mm of the one before it
    let step = vec2(area.width() - ov, area.height() - ov);
    let total = vec2(step.x * cols as f32 + ov, step.y * rows as f32 + ov);
    let mut pages = Vec::new();
    for (i, &(iw, ih)) in sizes.iter().enumerate() {
        let i = order[i];
        let (iw, ih) = (iw.max(1) as f32, ih.max(1) as f32);
        let k = (total.x / iw).min(total.y / ih);
        let size = vec2(iw * k, ih * k);
        let img = Rect::from_center_size(pos2(total.x / 2.0, total.y / 2.0), size);
        for r in 0..rows { for c in 0..cols {
            let win = Rect::from_min_size(pos2(c as f32 * step.x, r as f32 * step.y), area.size());
            let part = win.intersect(img);
            let mut page = Vec::new();
            if part.width() > 0.01 && part.height() > 0.01 {
                let dest = part.translate(area.min - win.min);
                let src = Rect::from_min_max(pos2((part.min.x - img.min.x) / size.x, (part.min.y - img.min.y) / size.y), pos2((part.max.x - img.min.x) / size.x, (part.max.y - img.min.y) / size.y));
                page.push(Placed { image: i, cell: area, dest, src });
            }
            pages.push(page);
        } }
    }
    pages
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pages_and_places() {
        let mut s = PrintSettings::default();
        let sizes = vec![(1920, 1080); 5];
        // one per page, fitted on A4 upright: full width minus margins
        let p = layout(&s, &sizes);
        assert_eq!(p.len(), 5);
        assert!((p[0][0].dest.width() - 190.0).abs() < 0.5);
        // four per page: two pages, the second with one image
        s.per_page = 4;
        let p = layout(&s, &sizes);
        assert_eq!((p.len(), p[1].len()), (2, 1));
        assert_eq!(p[1][0].image, 4);
        // one image four times on one page
        let s4 = PrintSettings { per_page: 4, repeat: 4, ..Default::default() };
        let p4 = layout(&s4, &sizes[..1]);
        assert_eq!((p4.len(), p4[0].len(), p4[0][3].image), (1, 4, 0));
        // any number per page: 5 makes a grid with room for 5
        let s5 = PrintSettings { per_page: 5, ..Default::default() };
        let (c, r) = s5.grid();
        assert!(c * r >= 5 && (c - 1) * r < 5);
        // filling crops the source
        s.size = SizeMode::Fill;
        let p = layout(&s, &sizes);
        assert!(p[0][0].src.width() < 1.0 || p[0][0].src.height() < 1.0);
        // half a page, landscape: the left half
        let s2 = PrintSettings { landscape: true, size: SizeMode::HalfPage, ..Default::default() };
        let p = layout(&s2, &sizes[..1]);
        assert!(p[0][0].dest.width() <= 277.0 / 2.0 + 0.5);
        // a 2 x 2 poster: four pages, the parts add up to the whole picture
        let s3 = PrintSettings { size: SizeMode::Poster, poster_overlap_mm: 0.0, ..Default::default() };
        let p = layout(&s3, &[(1000, 1000)]);
        assert_eq!(p.len(), 4);
        let sum: f32 = p.iter().flatten().map(|q| q.src.width() * q.src.height()).sum();
        assert!((sum - 1.0).abs() < 0.01, "{}", sum);
    }
}

/// One page drawn as a picture at `dpi` dots per inch, the same as it would come out of a printer
/// (used for "Save as PDF"). `images` are the pictures with their captions.
pub fn render_page(s: &PrintSettings, page: &[Placed], images: &[(&image::RgbaImage, String)], dpi: f32, page_no: usize, total: usize, title: &str, date: &str) -> image::RgbaImage {
    use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Stroke, StrokeDash, Transform};
    let (pw, ph) = s.page_mm();
    let k = dpi / 25.4;
    let (w, h) = ((pw * k).round() as u32, (ph * k).round() as u32);
    let mut pm = Pixmap::new(w.max(1), h.max(1)).expect("page");
    pm.fill(Color::WHITE);
    let font = crate::text::default_font();
    let mut ink = Paint::default(); ink.set_color_rgba8(70, 70, 70, 255); ink.anti_alias = true;
    // text with its top-left, centre or right end at a point (mm)
    let text = |pm: &mut Pixmap, t: &str, x: f32, y: f32, size_mm: f32, anchor: u8| {
        if t.is_empty() { return; }
        let l = crate::render::text_layout(t, &font, false, size_mm * k);
        let x0 = match anchor { 1 => x * k - l.width / 2.0, 2 => x * k - l.width, _ => x * k };
        if let Some(p) = crate::text::text_path(&l, x0, y * k) { pm.fill_path(&p, &ink, FillRule::Winding, Transform::identity(), None); }
    };
    for pl in page {
        let Some((img, cap)) = images.get(pl.image) else { continue };
        let (iw, ih) = img.dimensions();
        let sx = (pl.src.min.x * iw as f32).round() as u32; let sy = (pl.src.min.y * ih as f32).round() as u32;
        let sw = ((pl.src.width() * iw as f32).round() as u32).clamp(1, iw.saturating_sub(sx).max(1));
        let sh = ((pl.src.height() * ih as f32).round() as u32).clamp(1, ih.saturating_sub(sy).max(1));
        let (dw, dh) = (((pl.dest.width() * k).round() as u32).max(1), ((pl.dest.height() * k).round() as u32).max(1));
        let part = image::imageops::crop_imm(*img, sx, sy, sw, sh).to_image();
        let mut part = image::imageops::resize(&part, dw, dh, image::imageops::FilterType::Triangle);
        if s.gray { for p in part.pixels_mut() { let y = ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as u8; p[0] = y; p[1] = y; p[2] = y; } }
        let ppm = crate::render::image_to_pixmap(&part);
        pm.draw_pixmap((pl.dest.min.x * k).round() as i32, (pl.dest.min.y * k).round() as i32, ppm.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        if s.captions && s.size != SizeMode::Poster { text(&mut pm, cap, pl.cell.center().x, pl.cell.max.y - 5.0, 3.2, 1); }
        if s.cut_lines {
            let mut pb = PathBuilder::new();
            if let Some(r) = tiny_skia::Rect::from_ltrb(pl.cell.min.x * k, pl.cell.min.y * k, pl.cell.max.x * k, pl.cell.max.y * k) { pb.push_rect(r); }
            if let Some(p) = pb.finish() {
                let mut st = Stroke { width: (0.25 * k).max(1.0), ..Default::default() };
                st.dash = StrokeDash::new(vec![2.0 * k, 1.5 * k], 0.0);
                let mut grey = Paint::default(); grey.set_color_rgba8(150, 150, 150, 255); grey.anti_alias = true;
                pm.stroke_path(&p, &grey, &st, Transform::identity(), None);
            }
        }
    }
    if s.header_footer {
        let m = s.margin_mm.clamp(0.0, pw.min(ph) / 3.0);
        text(&mut pm, title, m, m, 3.2, 0);
        text(&mut pm, date, pw - m, m, 3.2, 2);
        let pn = crate::i18n::raw("Page {} of {}").replacen("{}", &page_no.to_string(), 1).replacen("{}", &total.to_string(), 1);
        text(&mut pm, &crate::i18n::vis(&pn), pw / 2.0, ph - m - 4.5, 3.2, 1);
    }
    crate::render::pixmap_to_image(&pm)
}
