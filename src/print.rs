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
}

#[derive(Clone, PartialEq, Debug)]
pub struct PrintSettings {
    pub paper: usize,
    pub landscape: bool,
    pub copies: u32,
    pub per_page: u32,
    /// for 2 and 3 per page: side by side (true) or one under another
    pub side_by_side: bool,
    pub size: SizeMode,
    pub custom_w_cm: f32,
    pub custom_h_cm: f32,
    pub margin_mm: f32,
    pub gap_mm: f32,
    pub captions: bool,
    pub cut_lines: bool,
    pub gray: bool,
}

impl Default for PrintSettings {
    fn default() -> Self {
        PrintSettings { paper: 0, landscape: false, copies: 1, per_page: 1, side_by_side: true, size: SizeMode::Fit, custom_w_cm: 10.0, custom_h_cm: 7.5,
            margin_mm: 10.0, gap_mm: 5.0, captions: false, cut_lines: false, gray: false }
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
        let wide = self.landscape;
        match n {
            1 => (1, 1),
            2 | 3 => if self.side_by_side { (n, 1) } else { (1, n) },
            4 => (2, 2),
            6 => if wide { (3, 2) } else { (2, 3) },
            8 => if wide { (4, 2) } else { (2, 4) },
            9 => (3, 3),
            n => { let c = (n as f32).sqrt().ceil() as u32; (c, n.div_ceil(c)) }
        }
    }
}

/// Lay out the given images (width and height in pixels, and whether a caption goes under each) on pages
pub fn layout(s: &PrintSettings, sizes: &[(u32, u32)]) -> Vec<Vec<Placed>> {
    let (pw, ph) = s.page_mm();
    let m = s.margin_mm.clamp(0.0, pw.min(ph) / 3.0);
    let area = Rect::from_min_max(pos2(m, m), pos2(pw - m, ph - m));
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
                SizeMode::Fit | SizeMode::Fill => room.size(),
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
            page.push(Placed { image: chunk_i * per + k, cell, dest, src });
        }
        pages.push(page);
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
        // filling crops the source
        s.size = SizeMode::Fill;
        let p = layout(&s, &sizes);
        assert!(p[0][0].src.width() < 1.0);
        // half a page, landscape: the left half
        let s2 = PrintSettings { landscape: true, size: SizeMode::HalfPage, ..Default::default() };
        let p = layout(&s2, &sizes[..1]);
        assert!(p[0][0].dest.width() <= 277.0 / 2.0 + 0.5);
    }
}
