//! Minimal PDF writer: one image per page, lossless (Flate) RGB.
use flate2::{write::ZlibEncoder, Compression};
use image::RgbaImage;
use std::io::Write;

pub fn write_pdf(path: &std::path::Path, pages: &[&RgbaImage]) -> std::io::Result<()> { write_pdf_q(path, pages, 0) }
/// `jpeg`: 0 keeps the pictures exact, 1 to 100 stores them as JPEG at that quality (much smaller files)
pub fn write_pdf_q(path: &std::path::Path, pages: &[&RgbaImage], jpeg: u8) -> std::io::Result<()> {
    // 96 dpi screen pixels -> points
    let sized: Vec<(&RgbaImage, f32, f32)> = pages.iter().map(|i| (*i, i.width() as f32 * 0.75, i.height() as f32 * 0.75)).collect();
    write_pdf_sized_q(path, &sized, jpeg)
}
/// Each page with its own size in points (1/72 inch)
pub fn write_pdf_sized(path: &std::path::Path, pages: &[(&RgbaImage, f32, f32)]) -> std::io::Result<()> { write_pdf_sized_q(path, pages, 0) }
pub fn write_pdf_sized_q(path: &std::path::Path, pages: &[(&RgbaImage, f32, f32)], jpeg: u8) -> std::io::Result<()> {
    let mut out: Vec<u8> = Vec::new();
    let mut offsets: Vec<usize> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let n = pages.len();
    // object numbers: 1 catalog, 2 pages, then per page: page, content, image
    let page_ids: Vec<usize> = (0..n).map(|i| 3 + i * 3).collect();
    let obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, id: usize, body: &[u8]| {
        while offsets.len() < id { offsets.push(0); }
        offsets[id - 1] = out.len();
        out.extend_from_slice(format!("{} 0 obj\n", id).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    obj(&mut out, &mut offsets, 1, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = page_ids.iter().map(|i| format!("{} 0 R", i)).collect();
    obj(&mut out, &mut offsets, 2, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), n).as_bytes());
    for (i, (img, pw, ph)) in pages.iter().enumerate() {
        let (w, h) = img.dimensions();
        let (pw, ph) = (*pw, *ph);
        let pid = page_ids[i];
        obj(&mut out, &mut offsets, pid, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>", pw, ph, pid + 2, pid + 1).as_bytes());
        let content = format!("q {:.2} 0 0 {:.2} 0 0 cm /Im0 Do Q", pw, ph);
        obj(&mut out, &mut offsets, pid + 1, format!("<< /Length {} >>\nstream\n{}\nendstream", content.len(), content).as_bytes());
        // flatten transparency onto white
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for p in img.pixels() {
            let a = p[3] as u32;
            for c in 0..3 { rgb.push(((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8); }
        }
        let (data, filter) = if jpeg > 0 {
            let mut v = Vec::new();
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, jpeg.min(100));
            enc.encode(&rgb, w, h, image::ExtendedColorType::Rgb8).map_err(std::io::Error::other)?;
            (v, "/DCTDecode")
        } else {
            let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
            z.write_all(&rgb)?;
            (z.finish()?, "/FlateDecode")
        };
        let mut body = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter {} /Length {} >>\nstream\n", w, h, filter, data.len()).into_bytes();
        body.extend_from_slice(&data);
        body.extend_from_slice(b"\nendstream");
        obj(&mut out, &mut offsets, pid + 2, &body);
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets { out.extend_from_slice(format!("{:010} 00000 n \n", o).as_bytes()); }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n", offsets.len() + 1, xref).as_bytes());
    std::fs::write(path, out)
}
