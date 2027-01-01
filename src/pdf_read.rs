//! Opening PDF files: each page becomes a picture to edit, and remembers its paper size
//! so it can be saved back as a PDF of the same size.
use image::RgbaImage;
use std::path::Path;

/// One page: the picture and the page size in points (1/72 inch)
pub struct PdfPage { pub img: RgbaImage, pub pt_w: f32, pub pt_h: f32 }

/// Pages are drawn at this many dots per inch: sharp enough to edit and print, small enough to stay quick
pub const DPI: f32 = 150.0;
/// The most pages opened from one file
pub const MAX_PAGES: usize = 100;

pub fn is_pdf(p: &Path) -> bool { p.extension().map(|e| e.eq_ignore_ascii_case("pdf")).unwrap_or(false) }

/// Read every page (up to MAX_PAGES). The second value is the real number of pages.
pub fn read_pdf(path: &Path) -> Result<(Vec<PdfPage>, usize), String> {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let pdf = Pdf::new(data).map_err(|e| match format!("{:?}", e) {
        s if s.contains("ncrypt") || s.contains("assword") => crate::i18n::raw("This PDF is locked with a password").to_string(),
        _ => crate::i18n::raw("This file is not a PDF that Lamha can read").to_string(),
    })?;
    let pages = pdf.pages();
    let total = pages.len();
    if total == 0 { return Err(crate::i18n::raw("This PDF has no pages").into()); }
    let cache = RenderCache::new();
    let settings = InterpreterSettings::default();
    let rs = RenderSettings::default();
    let mut out = Vec::new();
    for page in pages.iter().take(MAX_PAGES) {
        let (w, h) = page.render_dimensions();
        // a very big page is drawn smaller, so that it stays under about 5000 pixels on its long side
        let scale = (DPI / 72.0).min(5000.0 / w.max(h).max(1.0));
        let pm = render(page, &cache, &settings, &rs, &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE });
        let (pw, ph) = (pm.width() as u32, pm.height() as u32);
        // the background is white, so every pixel is solid and needs no un-premultiplying
        let img = RgbaImage::from_raw(pw, ph, pm.data_as_u8_slice().to_vec()).ok_or("page")?;
        out.push(PdfPage { img, pt_w: w, pt_h: h });
    }
    Ok((out, total))
}
