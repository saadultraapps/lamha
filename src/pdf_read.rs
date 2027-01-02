//! Opening PDF files: each page becomes a picture to edit, and remembers its paper size
//! so it can be saved back as a PDF of the same size.
use image::RgbaImage;
use std::path::Path;

/// One page: the picture and the page size in points (1/72 inch)
pub struct PdfPage { pub img: RgbaImage, pub pt_w: f32, pub pt_h: f32 }

/// Pages are drawn at this many dots per inch: sharp enough to edit and print, small enough to stay quick
pub const DPI: f32 = 150.0;
/// The most pages opened from one file at once
pub const MAX_PAGES: usize = 150;
/// Past these, opening may make Lamha slow: a warning
pub const EASY_PAGES: usize = 30;
pub const EASY_MB: u64 = 800;
/// Past this much memory, the pages are not opened at all
pub const MAX_MB: u64 = 2500;

pub fn is_pdf(p: &Path) -> bool { p.extension().map(|e| e.eq_ignore_ascii_case("pdf")).unwrap_or(false) }

fn load(path: &Path) -> Result<hayro::hayro_syntax::Pdf, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    hayro::hayro_syntax::Pdf::new(data).map_err(|e| match format!("{:?}", e) {
        s if s.contains("ncrypt") || s.contains("assword") => crate::i18n::raw("This PDF is locked with a password").to_string(),
        _ => crate::i18n::raw("This file is not a PDF that Lamha can read").to_string(),
    })
}
/// How much a page is enlarged when drawn: 150 dpi, but a very big page stays under about 5000 pixels on its long side
fn scale_for(w: f32, h: f32) -> f32 { (DPI / 72.0).min(5000.0 / w.max(h).max(1.0)) }
/// The size of every page in points, without drawing any
pub fn page_sizes(path: &Path) -> Result<Vec<(f32, f32)>, String> {
    let pdf = load(path)?;
    let sizes: Vec<(f32, f32)> = pdf.pages().iter().map(|p| p.render_dimensions()).collect();
    if sizes.is_empty() { return Err(crate::i18n::raw("This PDF has no pages").into()); }
    Ok(sizes)
}
/// About how much memory the chosen pages take once open, in MB (the picture and its drawable copy)
pub fn memory_mb(sizes: &[(f32, f32)], pages: &[usize]) -> u64 {
    let px: f64 = pages.iter().filter_map(|&i| sizes.get(i)).map(|&(w, h)| { let s = scale_for(w, h); (w * s) as f64 * (h * s) as f64 }).sum();
    (px * 8.0 / 1_048_576.0).ceil() as u64
}
/// "1-3, 5, 8-" into page indexes (from 0), in order and without repeats. None when the text has a mistake.
pub fn parse_pages(text: &str, total: usize) -> Option<Vec<usize>> {
    let mut out = Vec::new();
    let t = text.replace(['،', ';'], ",").replace(['–', '—'], "-");
    let t: String = t.chars().map(|c| match c { '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8), _ => c }).collect();
    for part in t.split(',').map(|p| p.trim()).filter(|p| !p.is_empty()) {
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (a.trim(), b.trim()),
            None => (part, part),
        };
        let a: usize = if a.is_empty() { 1 } else { a.parse().ok()? };
        let b: usize = if b.is_empty() { total } else { b.parse().ok()? };
        if a == 0 || b < a || a > total { return None; }
        for p in a..=b.min(total) { if !out.contains(&(p - 1)) { out.push(p - 1); } }
    }
    out.sort_unstable();
    if out.is_empty() { None } else { Some(out) }
}
/// Draw the chosen pages (indexes from 0)
pub fn read_pages(path: &Path, want: &[usize]) -> Result<Vec<(usize, PdfPage)>, String> {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
    let pdf = load(path)?;
    let pages = pdf.pages();
    let cache = RenderCache::new();
    let settings = InterpreterSettings::default();
    let rs = RenderSettings::default();
    let mut out = Vec::new();
    for &i in want.iter().take(MAX_PAGES) {
        let Some(page) = pages.get(i) else { continue };
        let (w, h) = page.render_dimensions();
        let scale = scale_for(w, h);
        let pm = render(page, &cache, &settings, &rs, &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE });
        let (pw, ph) = (pm.width() as u32, pm.height() as u32);
        // the background is white, so every pixel is solid and needs no un-premultiplying
        let img = RgbaImage::from_raw(pw, ph, pm.data_as_u8_slice().to_vec()).ok_or("page")?;
        out.push((i, PdfPage { img, pt_w: w, pt_h: h }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn page_lists() {
        assert_eq!(super::parse_pages("1-3, 5", 10), Some(vec![0, 1, 2, 4]));
        assert_eq!(super::parse_pages("8-", 10), Some(vec![7, 8, 9]));
        assert_eq!(super::parse_pages("٢، ٤", 10), Some(vec![1, 3]));
        assert_eq!(super::parse_pages("3, 1-2, 2", 10), Some(vec![0, 1, 2]));
        assert_eq!(super::parse_pages("12", 10), None);
        assert_eq!(super::parse_pages("abc", 10), None);
        assert_eq!(super::parse_pages("", 10), None);
    }
}
